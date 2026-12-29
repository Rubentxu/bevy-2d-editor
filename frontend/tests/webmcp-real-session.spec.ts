/**
 * webmcp-real-session — TASK-196 real-browser WebMCP evidence.
 *
 * Runs the real editor app in a real Chromium (Playwright-bundled
 * Chrome for Testing 151.0.7922.34, which exposes the imperative
 * WebMCP API as `navigator.modelContext` when launched with
 * `--enable-features=WebMCP,DevToolsWebMCPSupport` on a secure
 * context; `--enable-webmcp-testing` additionally enables the CDP
 * `WebMCP.invokeTool` testing verb, probed TASK-196). Discovery
 * and invocation happen through the DevTools protocol agent path
 * (`WebMCP.enable` → `toolsAdded` events, `WebMCP.invokeTool` →
 * `toolResponded`) — the same surface a browser agent uses — not
 * through page-side calls into the adapter. The fake-client node
 * proof (`webmcp-adapter.test.ts`) is the regression suite; this
 * spec is the real-browser evidence and must stay a single file
 * run with `--workers=1`.
 *
 * Binary resolution (TASK-385): $CHROME_151_PATH override, then
 * the pinned Chrome 151 path. Other Playwright chromium builds
 * are NOT substituted automatically: the 2026-12-25 probe found
 * no `navigator.modelContext` on 160/161, and TASK-589 then
 * probed those builds on a secure localhost context — they DO
 * expose `document.modelContext.registerTool` (the adapter's
 * fallback location) and the full CDP round-trip below passes
 * on Chrome for Testing 161 via $CHROME_151_PATH. The pinned
 * resolution still does not silently swap binaries: pointing
 * the override at a newer build is an explicit operator choice
 * and must be reported as that build, not as Chrome 151. When no
 * resolved binary exists the tests declare an environmental
 * NOT_RUN (annotation + skip reason, TASK-332 pattern) instead
 * of failing on infrastructure.
 *
 * TASK-589 extends the round-trip with the session build lane
 * (`build.plan` / `build.prepare` / `build.verify` over CDP;
 * `build.execute` must stay unannounced without a linked host).
 *
 * Run (from `frontend/`):
 *   npx playwright test tests/webmcp-real-session.spec.ts --workers=1
 *
 * @full-equivalent — needs the WASM engine via the dev server.
 */

import {
  expect,
  test,
  chromium,
  type Page,
  type TestInfo,
} from "@playwright/test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const CHROME_151 = path.join(
  os.homedir(),
  ".cache/ms-playwright/chromium-1234/chrome-linux64/chrome",
);
/**
 * Resolve the Chrome 151 binary for the real-session run
 * (TASK-385): $CHROME_151_PATH override, then the pinned
 * chromium-1234 path. No substitution with other Playwright
 * chromium builds (160/161 probed 2026-12-25 lack the surface
 * under the 151 flags). Null when absent — callers declare
 * NOT_RUN (TASK-332).
 */
function resolveChromium(): string | null {
  const pinned = [process.env.CHROME_151_PATH, CHROME_151].filter(
    (p): p is string => !!p,
  );
  for (const p of pinned) {
    if (fs.existsSync(p)) return p;
  }
  return null;
}

/** Environmental NOT_RUN verdict when no Chrome 151 binary exists. */
function resolveChromiumOrSkip(testInfo: TestInfo): string | null {
  const resolved = resolveChromium();
  if (resolved) return resolved;
  const reason =
    "NOT_RUN: Chrome 151 binary not found (looked at $CHROME_151_PATH " +
    `and pinned path ${CHROME_151}; no automatic substitution with other ` +
    "chromium builds — 160/161 expose document.modelContext instead and " +
    "work when pointed at explicitly via $CHROME_151_PATH, TASK-589)";
  testInfo.annotations.push({ type: "NOT_RUN", description: reason });
  console.log(reason);
  test.skip(true, reason);
  return null;
}

const WEBMCP_FLAGS = [
  "--enable-features=WebMCP,DevToolsWebMCPSupport",
  "--enable-webmcp-testing",
];
const WASM_LOAD_TIMEOUT = 90_000;
const INVOKE_TIMEOUT = 30_000;

const EXPECTED_TOOL_NAMES_SORTED = [
  "build.cancel",
  "build.plan",
  "build.prepare",
  "build.status",
  "build.verify",
  "capabilities.list",
  "component.add",
  "component.remove",
  "component.schemas",
  "component.set_field",
  "component.set_field_multiple",
  "describe",
  "discover",
  "entity.create",
  "entity.delete",
  "entity.get",
  "entity.list",
  "entity.rename",
  "entity.reparent",
  "inspect",
  "playground.run",
  "playground.snapshot",
  "runtime.batch",
  "runtime.cancel",
  "runtime.close",
  "runtime.inspect",
  "runtime.launch",
  "runtime.step",
  "runtime.tape",
  "scene.get",
  "scene.undo",
];

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "webmcp-scene",
  name: "WebMCP Scene",
  entities: [
    {
      id: "webmcp-target",
      name: "Before",
      components: [
        { type_id: "editor.Name", values: { name: "Before" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 1, y: 2 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

interface CdpToolInfo {
  name: string;
  description?: string;
  inputSchema?: unknown;
  frameId?: string;
}

type WebMcpClient = Awaited<
  ReturnType<
    Awaited<ReturnType<typeof chromium.launch>>["newContext"]
  >["newCDPSession"]
>;

async function loadCustomScene(page: Page): Promise<void> {
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    const w = window as unknown as {
      load_scene_json: (json: string) => unknown;
    };
    return (w as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(page.locator("text=Before").first()).toBeVisible({
    timeout: 30_000,
  });
}

function invokeTool(
  client: WebMcpClient,
  frameId: string,
  toolName: string,
  input: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    // Playwright's CDPSession.off throws for handlers registered
    // through its typed overlay, so listeners stay attached and
    // self-disable via `settled` (bounded spec: a handful of calls).
    let settled = false;
    const timer = setTimeout(() => {
      settled = true;
      reject(new Error(`invokeTool ${toolName} timed out`));
    }, INVOKE_TIMEOUT);
    const onResponded = (event: {
      invocationId?: string;
      status?: string;
      output?: { content?: Array<{ type: string; text: string }> };
    }) => {
      if (settled) return;
      // invocationId is assigned by the send() resolution below; an
      // event arriving before that microtask still belongs to this
      // (sequential, single-flight) invocation.
      if (invocationId !== undefined && event.invocationId !== invocationId) {
        return;
      }
      settled = true;
      clearTimeout(timer);
      if (event.status !== "Completed") {
        reject(
          new Error(
            `invokeTool ${toolName} status=${event.status ?? "?"} output=${JSON.stringify(event.output)}`,
          ),
        );
        return;
      }
      const text = (event.output?.content ?? [])
        .filter((part) => part.type === "text")
        .map((part) => part.text)
        .join("");
      try {
        resolve(JSON.parse(text) as Record<string, unknown>);
      } catch {
        reject(new Error(`invokeTool ${toolName} non-JSON output: ${text}`));
      }
    };
    let invocationId: string | undefined;
    client.on("WebMCP.toolResponded" as never, onResponded as never);
    client
      .send("WebMCP.invokeTool" as never, { toolName, input, frameId } as never)
      .then((result: unknown) => {
        invocationId = (result as { invocationId: string }).invocationId;
      })
      .catch((error: unknown) => {
        settled = true;
        clearTimeout(timer);
        reject(error instanceof Error ? error : new Error(String(error)));
      });
  });
}

test.describe("WebMCP real session (TASK-196)", { tag: ["@full"] }, () => {
  test("real Chromium discovers and invokes WebMCP tools on the graphic session", async ({}, testInfo) => {
    test.setTimeout(300_000);
    const chromePath = resolveChromiumOrSkip(testInfo);
    if (!chromePath) return;

    const browser = await chromium.launch({
      executablePath: chromePath,
      headless: true,
      args: WEBMCP_FLAGS,
    });
    try {
      const context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on("pageerror", (error) => pageErrors.push(String(error)));

      const client = (await context.newCDPSession(
        page,
      )) as unknown as WebMcpClient;
      const discovered = new Map<string, CdpToolInfo>();
      let frameId = "";
      (
        client as unknown as {
          on: (
            event: string,
            handler: (e: { tools: CdpToolInfo[] }) => void,
          ) => void;
        }
      ).on("WebMCP.toolsAdded", (event) => {
        for (const tool of event.tools) {
          discovered.set(tool.name, tool);
          if (tool.frameId) frameId = tool.frameId;
        }
      });
      await client.send("WebMCP.enable" as never, {} as never);

      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

      // Real WebMCP API present in this browser/context: Chromium
      // 151 exposes it on `navigator`, newer builds (160/161,
      // probed TASK-196 + TASK-589 on a secure localhost context)
      // on `document` — the adapter supports both locations.
      const hasModelContext = await page.evaluate(
        () =>
          typeof (
            navigator as unknown as {
              modelContext?: { registerTool?: unknown };
            }
          ).modelContext?.registerTool === "function" ||
          typeof (
            document as unknown as {
              modelContext?: { registerTool?: unknown };
            }
          ).modelContext?.registerTool === "function",
      );
      expect(
        hasModelContext,
        "modelContext.registerTool present (navigator on 151, document on newer builds)",
      ).toBe(true);

      await loadCustomScene(page);

      // Discovery through the agent-facing CDP surface.
      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBe(EXPECTED_TOOL_NAMES_SORTED.length);
      expect([...discovered.keys()].sort()).toEqual(EXPECTED_TOOL_NAMES_SORTED);
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe(
        "",
      );

      // Read: inspect over the open document.
      const inspected = await invokeTool(client, frameId, "inspect", {});
      expect(
        inspected.ok,
        `inspect payload: ${JSON.stringify(inspected)}`,
      ).toBe(true);
      const entities = inspected.entities as Array<Record<string, unknown>>;
      expect(entities.some((e) => e.name === "Before")).toBe(true);

      // Mutation: rename through the real dispatcher; visible in the GUI.
      const renamed = await invokeTool(client, frameId, "entity.rename", {
        entity_id: "webmcp-target",
        new_name: "After",
      });
      expect(
        renamed.ok,
        `entity.rename payload: ${JSON.stringify(renamed)}`,
      ).toBe(true);
      await expect(page.locator("text=After").first()).toBeVisible({
        timeout: 15_000,
      });
      const gotAfter = await invokeTool(client, frameId, "entity.get", {
        entity_id: "webmcp-target",
      });
      expect(
        (gotAfter.entity as Record<string, unknown>).name,
        "entity.get sees the tool rename in the same session store",
      ).toBe("After");

      // Undo through the tool unwinds the shared GUI history.
      const undone = await invokeTool(client, frameId, "scene.undo", {});
      expect(undone.ok, `scene.undo payload: ${JSON.stringify(undone)}`).toBe(
        true,
      );
      await expect(page.locator("text=Before").first()).toBeVisible({
        timeout: 15_000,
      });
      const gotBack = await invokeTool(client, frameId, "entity.get", {
        entity_id: "webmcp-target",
      });
      expect(
        (gotBack.entity as Record<string, unknown>).name,
        "undo restores the pre-tool name in the session",
      ).toBe("Before");

      // TASK-589 session build lane over CDP: plan is local and
      // never claims execution; prepare demands both confirmations
      // separately; build.execute is absent (no linked host), so
      // only effective operations are announced.
      expect(
        discovered.has("build.execute"),
        "TASK-589: build.execute not announced without a linked host",
      ).toBe(false);
      const buildPlan = await invokeTool(client, frameId, "build.plan", {});
      expect(
        buildPlan.ok,
        `build.plan payload: ${JSON.stringify(buildPlan)}`,
      ).toBe(true);
      expect(buildPlan.executed, "build.plan never claims execution").toBe(
        false,
      );
      const buildIdentity = buildPlan.identity as Record<string, unknown>;
      expect(
        typeof buildIdentity.revision,
        "build.plan identity carries the revision fingerprint",
      ).toBe("string");
      const unconfirmed = await invokeTool(client, frameId, "build.prepare", {
        destination: "dist/games/webmcp-real",
        confirm_destination: true,
      });
      expect(
        unconfirmed.ok,
        `build.prepare without execution confirmation refused: ${JSON.stringify(unconfirmed)}`,
      ).toBe(false);
      expect(
        (unconfirmed.error as Record<string, unknown>).cause,
        "build.prepare: typed confirmation_required",
      ).toBe("confirmation_required");
      if (buildPlan.phase === "planned") {
        const prepared = await invokeTool(
          client,
          frameId,
          "build.prepare",
          {
            destination: "dist/games/webmcp-real",
            confirm_destination: true,
            confirm_execution: true,
            expected_revision: buildIdentity.revision,
          },
        );
        expect(
          prepared.ok,
          `build.prepare payload: ${JSON.stringify(prepared)}`,
        ).toBe(true);
        expect(prepared.phase, "prepared, not built").toBe("prepared");
        expect(prepared.executed, "browser produced data, ran no build").toBe(
          false,
        );
        expect(
          prepared.native_build_executed,
          "never declares a built executable from data production",
        ).toBe(false);
        expect(
          typeof prepared.package_sha256,
          "prepared package identified by sha256",
        ).toBe("string");
        const verified = await invokeTool(client, frameId, "build.verify", {
          operation_id: prepared.operation_id,
        });
        expect(
          verified.ok,
          `build.verify payload: ${JSON.stringify(verified)}`,
        ).toBe(true);
        expect(verified.phase).toBe("verified");
      }

      expect(pageErrors, "no page errors during the WebMCP session").toEqual(
        [],
      );
      await context.close();
    } finally {
      await browser.close();
    }
  });

  test("without WebMCP flags the GUI still boots and edits (fallback)", async ({}, testInfo) => {
    test.setTimeout(300_000);
    const chromePath = resolveChromiumOrSkip(testInfo);
    if (!chromePath) return;

    const browser = await chromium.launch({
      executablePath: chromePath,
      headless: true,
      args: [],
    });
    try {
      const context = await browser.newContext();
      const page = await context.newPage();
      const pageErrors: string[] = [];
      page.on("pageerror", (error) => pageErrors.push(String(error)));

      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);

      const modelContextType = await page.evaluate(
        () =>
          typeof (navigator as unknown as { modelContext?: unknown })
            .modelContext,
      );
      expect(modelContextType, "no WebMCP without the feature flag").toBe(
        "undefined",
      );

      // GUI path untouched: scene loads and renders in the hierarchy.
      await loadCustomScene(page);
      expect(pageErrors, "no page errors on the fallback GUI path").toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});
