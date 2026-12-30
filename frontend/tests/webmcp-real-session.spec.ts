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
 * TASK-794 adds the rig lane: `rig.get`,
 * `rig.set_instance_bone_rotation` and `rig.edit_clip_rotation_key`
 * over the real graphic session, contrasted against the shared Rust
 * golden (`crates/editor-application/tests/fixtures/
 * rig-webmcp-golden.json`, proven service == CLI == MCP in
 * `rig_parity.rs`) from the same initial input on both the WebMCP and
 * GUI lanes, covering stale revision, unknown instance/bone, session
 * change and per-channel permission metadata. Focal launcher:
 * `playwright.task794.config.ts` (own vite port 53794).
 *
 * TASK-796 adds the level lane: `asset.open`,
 * `asset.create_tile_layer`, `asset.paint_tile` and
 * `asset.erase_tile` over the real graphic session: open A, open
 * B, create+paint in B with the revision CAS, read the cell back
 * after reopening (and through the GUI-side Rust read), and prove
 * A unchanged; session change, stale revision and per-channel
 * permission metadata refuse without mutating. Focal launcher:
 * `playwright.task796.config.ts` (own vite port 53796).
 *
 * TASK-795 adds the animation lane: `anim.clip_list`,
 * `anim.clip_upsert`, `anim.marker_add` and `anim.assign` over the
 * real graphic session: rename the clip shared by two entities
 * (upsert under the new name, add its marker, re-assign both) with
 * the revision CAS, read markers/bindings back through GUI-side
 * Rust reads, persist through the GUI save channel and verify
 * after a full reload; session change, stale revision, typed
 * domain errors and per-channel permission metadata refuse
 * without mutating. Focal launcher:
 * `playwright.task795.config.ts` (own vite port 53795).
 *
 * TASK-797 adds the logic lane: `logic.open`, `logic.validate`,
 * `logic.apply_command` and `logic.bind` over the real graphic
 * session: author the TASK-780 movement rule (sensor.key_pressed
 * ArrowRight -> actuator.set_velocity right 220) through guarded
 * applies, validate it, bind it to one actor, and prove with one
 * fixed headless tick (the Rust `logic_studio_tick` read) that
 * only the bound actor receives the velocity action while the
 * bystander evaluates nothing; session change, stale graph/scene
 * revisions and per-channel permission metadata refuse without
 * mutating. Focal launcher: `playwright.task797.config.ts` (own
 * vite port 53797). Declared limit: lane edits live in the
 * graphic session's live graph copy; the OPFS body sync stays on
 * the GUI dispatch channel, so no save+reload leg is claimed.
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
import { fileURLToPath } from "node:url";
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
  "anim.assign",
  "anim.clip_list",
  "anim.clip_upsert",
  "anim.marker_add",
  "asset.create_tile_layer",
  "asset.erase_tile",
  "asset.open",
  "asset.paint_tile",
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
  "entity.templates",
  "inspect",
  "logic.apply_command",
  "logic.bind",
  "logic.open",
  "logic.validate",
  "playground.run",
  "playground.snapshot",
  "rig.edit_clip_rotation_key",
  "rig.get",
  "rig.set_instance_bone_rotation",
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
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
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
        const prepared = await invokeTool(client, frameId, "build.prepare", {
          destination: "dist/games/webmcp-real",
          confirm_destination: true,
          confirm_execution: true,
          expected_revision: buildIdentity.revision,
        });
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

// ── TASK-794: rig lane over the real graphic session ─────────────

interface RigGolden {
  scene: { scene_id: string; name: string };
  steps: Array<{
    tool: string;
    rig_revision: string;
    changed: string[];
  }>;
  errors: {
    stale_revision: {
      code: string;
      message: string;
      expected_revision: string;
      actual_revision: string;
    };
    unknown_instance: { code: string; message: string; instance: string };
    unknown_bone: { code: string; message: string };
  };
  final: {
    summary: Record<string, unknown>;
    definition_id: string;
    default_instance: string;
    default_instance_overrides: Record<string, unknown>;
    hero_b_overrides: Record<string, unknown>;
    hero_b_chest_clip_key0: number;
  };
}

/**
 * TASK-794 shared golden, proved equal to the Rust service, CLI
 * dispatch and real MCP stdio binary by
 * `crates/editor-application/tests/rig_parity.rs`. Both browser
 * lanes below replay its scenario from the same initial scene and
 * compare their revisions, effect fields and typed errors against
 * it — never GUI against WebMCP alone.
 */
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const RIG_GOLDEN: RigGolden = JSON.parse(
  fs.readFileSync(
    path.resolve(
      SPEC_DIR,
      "../../crates/editor-application/tests/fixtures/rig-webmcp-golden.json",
    ),
    "utf-8",
  ),
) as RigGolden;

const RIG_SCENE = {
  version: "0.1",
  scene_id: "webmcp-rig",
  name: "WebMCP Rig",
  entities: [
    {
      id: "rig-target",
      name: "RigTarget",
      components: [
        { type_id: "editor.Name", values: { name: "RigTarget" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

const RIG_OTHER_SCENE = {
  version: "0.1",
  scene_id: "webmcp-rig-other",
  name: "Other Rig Scene",
  entities: [
    {
      id: "rig-other-target",
      name: "OtherTarget",
      components: [
        { type_id: "editor.Name", values: { name: "OtherTarget" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

function asRecord(value: unknown): Record<string, unknown> {
  return typeof value === "object" && value !== null
    ? (value as Record<string, unknown>)
    : {};
}

/** Call one production bridge function exposed via __editorTest__. */
async function bridgeCall(
  page: Page,
  name: string,
  args: unknown[],
): Promise<Record<string, unknown>> {
  const raw: unknown = await page.evaluate(
    ({ bridgeName, bridgeArgs }) => {
      const test = (
        window as unknown as {
          __editorTest__?: Record<string, (...a: unknown[]) => unknown>;
        }
      ).__editorTest__;
      const fn = test?.[bridgeName];
      if (typeof fn !== "function") {
        throw new Error(`__editorTest__.${bridgeName} is not available`);
      }
      return fn(...bridgeArgs);
    },
    { bridgeName: name, bridgeArgs: args },
  );
  if (typeof raw === "string") {
    return JSON.parse(raw) as Record<string, unknown>;
  }
  return asRecord(raw);
}

async function loadRigScene(
  page: Page,
  scene: Record<string, unknown>,
  visibleText: string,
): Promise<void> {
  await page.waitForFunction(
    () =>
      typeof (
        window as unknown as {
          __editorTest__?: { load_scene_json?: unknown };
        }
      ).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((sceneJson) => {
    const test = (
      window as unknown as {
        __editorTest__?: { load_scene_json?: (json: string) => unknown };
      }
    ).__editorTest__;
    test?.load_scene_json?.(JSON.stringify(sceneJson));
  }, scene);
  await expect(page.locator(`text=${visibleText}`).first()).toBeVisible({
    timeout: 30_000,
  });
}

async function readRigStudio(page: Page): Promise<Record<string, unknown>> {
  const payload = await bridgeCall(page, "get_rig_studio", []);
  expect(payload.ok, `get_rig_studio: ${JSON.stringify(payload)}`).toBe(true);
  return payload;
}

async function rigState(page: Page): Promise<Record<string, unknown>> {
  const payload = await readRigStudio(page);
  expect(payload.state, "rig state present").toBeTruthy();
  return asRecord(payload.state);
}

function instanceById(
  state: Record<string, unknown>,
  id: string,
): Record<string, unknown> {
  const instances = (state.instances as Record<string, unknown>[]) ?? [];
  const found = instances.find((instance) => instance.id === id);
  expect(found, `instance ${id} present`).toBeTruthy();
  return asRecord(found);
}

function overrides(
  state: Record<string, unknown>,
  instanceId: string,
): Record<string, unknown> {
  const pose = asRecord(instanceById(state, instanceId).pose);
  return asRecord(pose.overrides);
}

function chestKeyValue(
  state: Record<string, unknown>,
  instanceId: string,
  clipName: string,
  bone: string,
  keyIndex: number,
): unknown {
  const clips = (instanceById(state, instanceId).clips ?? []) as Record<
    string,
    unknown
  >[];
  const clip = clips.find((candidate) => candidate.name === clipName);
  expect(clip, `clip ${clipName} present`).toBeTruthy();
  const tracks = (asRecord(clip).tracks ?? []) as Record<string, unknown>[];
  const track = tracks.find((candidate) => candidate.bone === bone);
  expect(track, `track ${bone} present`).toBeTruthy();
  const rotation = (asRecord(track).rotation ?? []) as Record<
    string,
    unknown
  >[];
  return rotation[keyIndex]?.rotation_rad;
}

/**
 * Setup shared by GUI and WebMCP: create the biped (seed 42), add the
 * second instance `hero_b` and bake the `walk` clip through the
 * production bridge. Every step must land on the native golden
 * revision — a WASM/native divergence fails here, not silently.
 */
async function setupRigScenario(page: Page): Promise<void> {
  const created = await bridgeCall(page, "rig_studio_create_template", [
    "biped",
    180,
    "",
    false,
  ]);
  expect(created.ok, `rig create: ${JSON.stringify(created)}`).toBe(true);
  expect(
    created.revision,
    "browser WASM create revision equals the native golden",
  ).toBe(RIG_GOLDEN.steps[0].rig_revision);
  expect(asRecord(created.delta).changed).toEqual(RIG_GOLDEN.steps[0].changed);

  const added = await bridgeCall(page, "rig_studio_add_instance", [
    RIG_GOLDEN.final.definition_id,
    "hero_b",
    created.revision,
    false,
  ]);
  expect(added.ok, `rig add instance: ${JSON.stringify(added)}`).toBe(true);
  expect(added.revision).toBe(RIG_GOLDEN.steps[1].rig_revision);
  expect(asRecord(added.delta).changed).toEqual(RIG_GOLDEN.steps[1].changed);

  const walked = await bridgeCall(page, "rig_studio_generate_walk", [
    "walk",
    added.revision,
    false,
  ]);
  expect(walked.ok, `rig walk: ${JSON.stringify(walked)}`).toBe(true);
  expect(walked.revision).toBe(RIG_GOLDEN.steps[2].rig_revision);
  expect(asRecord(walked.delta).changed).toEqual(RIG_GOLDEN.steps[2].changed);
}

/**
 * TASK-796: seed one level asset in the in-session catalog through
 * the production bridge (same helper shape as TASK-757). Duplicate
 * creates resolve against the live catalog so a retry is harmless.
 */
async function ensureLevelAsset(
  page: Page,
  logicalPath: string,
): Promise<void> {
  await page.waitForFunction(
    () =>
      typeof (
        window as unknown as {
          __editorTest__?: { create_scene_asset?: unknown };
        }
      ).__editorTest__?.create_scene_asset === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  try {
    const created = await bridgeCall(page, "create_scene_asset", [
      logicalPath,
      "level",
    ]);
    expect(
      typeof created.asset_id,
      `create_scene_asset(${logicalPath}): ${JSON.stringify(created)}`,
    ).toBe("string");
  } catch (error) {
    if (!String(error).includes("Duplicate")) throw error;
    const catalog = await bridgeCall(page, "get_scene_asset_catalog_json", []);
    const entries = (
      Array.isArray(catalog) ? catalog : ((catalog.entries as unknown[]) ?? [])
    ) as Record<string, unknown>[];
    const existing = entries.find(
      (entry) => entry.logical_path === logicalPath,
    );
    expect(existing?.asset_id, `catalog holds ${logicalPath}`).toBeTruthy();
  }
}

/**
 * TASK-796: persist the focused asset through the GUI save channel.
 * `save_scene_asset` answers a plain confirmation string (not JSON),
 * so this cannot go through the JSON-parsing `bridgeCall`.
 */
async function saveFocusedAsset(page: Page): Promise<string> {
  const raw: unknown = await page.evaluate(async () => {
    const test = (
      window as unknown as {
        __editorTest__?: {
          save_scene_asset?: () => Promise<unknown> | unknown;
        };
      }
    ).__editorTest__;
    if (typeof test?.save_scene_asset !== "function") {
      throw new Error("__editorTest__.save_scene_asset is not available");
    }
    return test.save_scene_asset();
  });
  return typeof raw === "string" ? raw : JSON.stringify(raw);
}

test.describe("WebMCP rig lane (TASK-794)", { tag: ["@full"] }, () => {
  test("rig tools over the real graphic session match the GUI and MCP golden", async ({}, testInfo) => {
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
      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBe(EXPECTED_TOOL_NAMES_SORTED.length);
      expect(
        discovered.has("rig.get") &&
          discovered.has("rig.edit_clip_rotation_key") &&
          discovered.has("rig.set_instance_bone_rotation"),
        "three rig tools announced over CDP",
      ).toBe(true);
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe(
        "",
      );

      // Initial input shared by every channel: a rig-less scene.
      await loadRigScene(page, RIG_SCENE, "RigTarget");
      const emptyRead = await readRigStudio(page);
      expect(emptyRead.state, "no rig before the scenario").toBeNull();
      expect(emptyRead.revision, "no revision before the scenario").toBeNull();

      // ── WebMCP lane (AC1) ──────────────────────────────────────
      await setupRigScenario(page);
      const initialGet = await invokeTool(client, frameId, "rig.get", {});
      expect(
        initialGet.ok,
        `rig.get payload: ${JSON.stringify(initialGet)}`,
      ).toBe(true);
      expect(initialGet.tool).toBe("rig.get");
      expect(initialGet.scene_id).toBe(RIG_GOLDEN.scene.scene_id);
      expect(initialGet.name).toBe(RIG_GOLDEN.scene.name);
      expect(initialGet.rig_revision).toBe(RIG_GOLDEN.steps[2].rig_revision);
      expect(initialGet.rig).toEqual({
        ...RIG_GOLDEN.final.summary,
        rig_revision: RIG_GOLDEN.steps[2].rig_revision,
      });

      // Edit the chest key of the walk clip with the observed rig
      // revision; the snapshot proves the effect on the selected
      // instance and the sibling instance stays untouched.
      const edit = await invokeTool(
        client,
        frameId,
        "rig.edit_clip_rotation_key",
        {
          clip_name: "walk",
          bone: "chest",
          key_index: 0,
          rotation_rad: 0.5,
          expected_revision: initialGet.rig_revision,
          expected_scene_id: initialGet.scene_id,
          include_snapshot: true,
        },
      );
      expect(edit.ok, `edit key payload: ${JSON.stringify(edit)}`).toBe(true);
      expect(edit.tool).toBe("rig.edit_clip_rotation_key");
      expect(edit.scene_id).toBe(RIG_GOLDEN.scene.scene_id);
      expect(edit.rig_revision).toBe(RIG_GOLDEN.steps[3].rig_revision);
      expect(edit.delta).toEqual({
        before_revision: RIG_GOLDEN.steps[2].rig_revision,
        after_revision: RIG_GOLDEN.steps[3].rig_revision,
        changed: RIG_GOLDEN.steps[3].changed,
      });
      expect(edit.response_mode).toBe("snapshot");
      let state = await rigState(page);
      expect(chestKeyValue(state, "hero_b", "walk", "chest", 0)).toBeCloseTo(
        RIG_GOLDEN.final.hero_b_chest_clip_key0,
        6,
      );
      expect(overrides(state, RIG_GOLDEN.final.default_instance)).toEqual(
        RIG_GOLDEN.final.default_instance_overrides,
      );

      // Rotate hero_b's chest: hero_b changes; the default instance
      // and the clip key remain exactly as they were.
      const rotated = await invokeTool(
        client,
        frameId,
        "rig.set_instance_bone_rotation",
        {
          instance_id: "hero_b",
          bone: "chest",
          rotation_rad: 0.75,
          expected_revision: edit.rig_revision,
          expected_scene_id: initialGet.scene_id,
          include_snapshot: true,
        },
      );
      expect(
        rotated.ok,
        `rotate bone payload: ${JSON.stringify(rotated)}`,
      ).toBe(true);
      expect(rotated.tool).toBe("rig.set_instance_bone_rotation");
      expect(rotated.scene_id).toBe(RIG_GOLDEN.scene.scene_id);
      expect(rotated.rig_revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(rotated.delta).toEqual({
        before_revision: RIG_GOLDEN.steps[3].rig_revision,
        after_revision: RIG_GOLDEN.steps[4].rig_revision,
        changed: RIG_GOLDEN.steps[4].changed,
      });
      expect(rotated.response_mode).toBe("snapshot");
      state = await rigState(page);
      expect(overrides(state, "hero_b")).toEqual(
        RIG_GOLDEN.final.hero_b_overrides,
      );
      expect(overrides(state, RIG_GOLDEN.final.default_instance)).toEqual(
        RIG_GOLDEN.final.default_instance_overrides,
      );
      expect(chestKeyValue(state, "hero_b", "walk", "chest", 0)).toBeCloseTo(
        RIG_GOLDEN.final.hero_b_chest_clip_key0,
        6,
      );
      const webmcpFinalState = state;

      const readBack = await invokeTool(client, frameId, "rig.get", {});
      expect(
        readBack.ok,
        `rig.get readback payload: ${JSON.stringify(readBack)}`,
      ).toBe(true);
      expect(readBack.rig_revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(readBack.rig).toEqual(RIG_GOLDEN.final.summary);

      // ── AC2/AC3: typed errors over WebMCP ──────────────────────
      // Stale revision: typed revision_conflict carrying the Rust
      // message and expected/actual revisions; nothing mutates.
      const stale = await invokeTool(
        client,
        frameId,
        "rig.set_instance_bone_rotation",
        {
          instance_id: "hero_b",
          bone: "chest",
          rotation_rad: 0.9,
          expected_revision: RIG_GOLDEN.steps[3].rig_revision,
          expected_scene_id: RIG_GOLDEN.scene.scene_id,
        },
      );
      expect(stale.ok, `stale payload: ${JSON.stringify(stale)}`).toBe(false);
      expect(stale.tool).toBe("rig.set_instance_bone_rotation");
      const staleError = asRecord(stale.error);
      expect(staleError.cause).toBe(RIG_GOLDEN.errors.stale_revision.code);
      expect(staleError.message).toBe(RIG_GOLDEN.errors.stale_revision.message);
      expect(staleError.expected_revision).toBe(
        RIG_GOLDEN.errors.stale_revision.expected_revision,
      );
      expect(staleError.actual_revision).toBe(
        RIG_GOLDEN.errors.stale_revision.actual_revision,
      );
      let afterRefusal = await readRigStudio(page);
      expect(afterRefusal.revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(overrides(asRecord(afterRefusal.state), "hero_b")).toEqual(
        RIG_GOLDEN.final.hero_b_overrides,
      );

      // Unknown instance: typed unknown_instance naming the instance.
      const unknownInstance = await invokeTool(
        client,
        frameId,
        "rig.set_instance_bone_rotation",
        {
          instance_id: "no-such-inst",
          bone: "chest",
          rotation_rad: 0.1,
          expected_revision: RIG_GOLDEN.steps[4].rig_revision,
          expected_scene_id: RIG_GOLDEN.scene.scene_id,
        },
      );
      expect(
        unknownInstance.ok,
        `unknown instance payload: ${JSON.stringify(unknownInstance)}`,
      ).toBe(false);
      const unknownInstanceError = asRecord(unknownInstance.error);
      expect(unknownInstanceError.cause).toBe("unknown_instance");
      expect(unknownInstanceError.message).toBe(
        RIG_GOLDEN.errors.unknown_instance.message,
      );
      expect(unknownInstanceError.instance).toBe(
        RIG_GOLDEN.errors.unknown_instance.instance,
      );

      // Unknown bone: typed invalid_input with the Rust message.
      const unknownBone = await invokeTool(
        client,
        frameId,
        "rig.set_instance_bone_rotation",
        {
          instance_id: "hero_b",
          bone: "no-such-bone",
          rotation_rad: 0.1,
          expected_revision: RIG_GOLDEN.steps[4].rig_revision,
          expected_scene_id: RIG_GOLDEN.scene.scene_id,
        },
      );
      expect(
        unknownBone.ok,
        `unknown bone payload: ${JSON.stringify(unknownBone)}`,
      ).toBe(false);
      const unknownBoneError = asRecord(unknownBone.error);
      expect(unknownBoneError.cause).toBe("invalid_input");
      expect(unknownBoneError.message).toBe(
        RIG_GOLDEN.errors.unknown_bone.message,
      );
      afterRefusal = await readRigStudio(page);
      expect(afterRefusal.revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(overrides(asRecord(afterRefusal.state), "hero_b")).toEqual(
        RIG_GOLDEN.final.hero_b_overrides,
      );

      // AC3 permission, identified by channel: the WebMCP surface
      // declares the permission each rig tool would require; the
      // local graphic session has no permission tier (advisory
      // metadata, docs/security-mcp-codemode-identity.md). Real
      // enforcement is the MCP server's --read-only gate, proved in
      // crates/editor-application/tests/rig_parity.rs.
      const describedGet = await invokeTool(client, frameId, "describe", {
        id: "rig.get",
      });
      expect(describedGet.ok).toBe(true);
      expect(describedGet.effect).toBe("read");
      expect(describedGet.required_permission).toBe("project.read");
      expect(describedGet.webmcp_tool).toBe("rig.get");
      for (const rigTool of [
        "rig.edit_clip_rotation_key",
        "rig.set_instance_bone_rotation",
      ]) {
        const described = await invokeTool(client, frameId, "describe", {
          id: rigTool,
        });
        expect(described.ok).toBe(true);
        expect(described.effect).toBe("external-write");
        expect(described.required_permission).toBe("project.external-write");
        expect(described.webmcp_tool).toBe(rigTool);
      }

      // AC3 session change: scene B holds its own rig at revision
      // r3 (the revision the caller holds). Only the scene token
      // from rig.get catches the switch; scene B stays untouched.
      await loadRigScene(page, RIG_OTHER_SCENE, "OtherTarget");
      await setupRigScenario(page);
      const otherBefore = await readRigStudio(page);
      expect(otherBefore.revision).toBe(RIG_GOLDEN.steps[2].rig_revision);
      const moved = await invokeTool(
        client,
        frameId,
        "rig.set_instance_bone_rotation",
        {
          instance_id: "hero_b",
          bone: "chest",
          rotation_rad: 2.0,
          expected_revision: otherBefore.revision,
          expected_scene_id: RIG_GOLDEN.scene.scene_id,
        },
      );
      expect(moved.ok, `session change payload: ${JSON.stringify(moved)}`).toBe(
        false,
      );
      const movedError = asRecord(moved.error);
      expect(movedError.cause).toBe("session_changed");
      expect(movedError.expected_scene_id).toBe(RIG_GOLDEN.scene.scene_id);
      expect(movedError.actual_scene_id).toBe("webmcp-rig-other");
      const otherAfter = await readRigStudio(page);
      expect(otherAfter.revision).toBe(RIG_GOLDEN.steps[2].rig_revision);
      expect(overrides(asRecord(otherAfter.state), "hero_b")).toEqual({});
      expect(
        overrides(
          asRecord(otherAfter.state),
          RIG_GOLDEN.final.default_instance,
        ),
      ).toEqual({});
      const otherGet = await invokeTool(client, frameId, "rig.get", {});
      expect(otherGet.ok).toBe(true);
      expect(otherGet.scene_id).toBe("webmcp-rig-other");
      expect(otherGet.rig_revision).toBe(RIG_GOLDEN.steps[2].rig_revision);

      // ── GUI lane from the same initial input (AC2) ─────────────
      // Reset to the same rig-less scene, replay the same setup and
      // the same two mutations through the production GUI bridge.
      await loadRigScene(page, RIG_SCENE, "RigTarget");
      await setupRigScenario(page);
      const guiBefore = await readRigStudio(page);
      expect(guiBefore.revision).toBe(RIG_GOLDEN.steps[2].rig_revision);
      const guiEdit = await bridgeCall(page, "rig_studio_edit_key", [
        "walk",
        "chest",
        0,
        0.5,
        guiBefore.revision,
        true,
      ]);
      expect(guiEdit.ok, `GUI edit key: ${JSON.stringify(guiEdit)}`).toBe(true);
      expect(guiEdit.revision).toBe(RIG_GOLDEN.steps[3].rig_revision);
      expect(asRecord(guiEdit.delta).changed).toEqual(
        RIG_GOLDEN.steps[3].changed,
      );
      expect(guiEdit.response_mode).toBe("snapshot");
      const guiRotated = await bridgeCall(
        page,
        "rig_studio_set_instance_bone_rotation",
        ["hero_b", "chest", 0.75, 0, guiEdit.revision, true],
      );
      expect(guiRotated.ok, `GUI rotate: ${JSON.stringify(guiRotated)}`).toBe(
        true,
      );
      expect(guiRotated.revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(asRecord(guiRotated.delta).changed).toEqual(
        RIG_GOLDEN.steps[4].changed,
      );
      const guiState = await rigState(page);
      expect(guiState, "GUI and WebMCP final rig states are identical").toEqual(
        webmcpFinalState,
      );
      expect(overrides(guiState, "hero_b")).toEqual(
        RIG_GOLDEN.final.hero_b_overrides,
      );
      expect(overrides(guiState, RIG_GOLDEN.final.default_instance)).toEqual(
        RIG_GOLDEN.final.default_instance_overrides,
      );
      expect(chestKeyValue(guiState, "hero_b", "walk", "chest", 0)).toBeCloseTo(
        RIG_GOLDEN.final.hero_b_chest_clip_key0,
        6,
      );

      // The GUI bridge error objects are byte-equal to the golden
      // (the same Rust service objects the WebMCP errors preserve
      // through their typed cause/message/fields).
      const guiStale = await bridgeCall(
        page,
        "rig_studio_set_instance_bone_rotation",
        ["hero_b", "chest", 0.9, 0, RIG_GOLDEN.steps[3].rig_revision, false],
      );
      expect(guiStale.ok).toBe(false);
      expect(guiStale.error).toEqual(RIG_GOLDEN.errors.stale_revision);
      const guiUnknownInstance = await bridgeCall(
        page,
        "rig_studio_set_instance_bone_rotation",
        [
          "no-such-inst",
          "chest",
          0.1,
          0,
          RIG_GOLDEN.steps[4].rig_revision,
          false,
        ],
      );
      expect(guiUnknownInstance.ok).toBe(false);
      expect(guiUnknownInstance.error).toEqual(
        RIG_GOLDEN.errors.unknown_instance,
      );
      const guiUnknownBone = await bridgeCall(
        page,
        "rig_studio_set_instance_bone_rotation",
        [
          "hero_b",
          "no-such-bone",
          0.1,
          0,
          RIG_GOLDEN.steps[4].rig_revision,
          false,
        ],
      );
      expect(guiUnknownBone.ok).toBe(false);
      expect(guiUnknownBone.error).toEqual(RIG_GOLDEN.errors.unknown_bone);
      const guiAfter = await readRigStudio(page);
      expect(guiAfter.revision).toBe(RIG_GOLDEN.steps[4].rig_revision);
      expect(overrides(asRecord(guiAfter.state), "hero_b")).toEqual(
        RIG_GOLDEN.final.hero_b_overrides,
      );

      expect(
        pageErrors,
        "no page errors during the rig WebMCP session",
      ).toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});

test.describe("WebMCP level lane (TASK-796)", { tag: ["@full"] }, () => {
  test("level tools over the real graphic session paint the focused asset only", async ({}, testInfo) => {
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
      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBe(EXPECTED_TOOL_NAMES_SORTED.length);
      expect(
        discovered.has("asset.open") &&
          discovered.has("asset.create_tile_layer") &&
          discovered.has("asset.paint_tile") &&
          discovered.has("asset.erase_tile"),
        "four level tools announced over CDP",
      ).toBe(true);
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe(
        "",
      );

      // Seed two level assets in the OPFS-backed catalog, then walk
      // the lane: open A first, then B, and mutate only B.
      await ensureLevelAsset(page, "levels/a");
      await ensureLevelAsset(page, "levels/b");

      const openA = await invokeTool(client, frameId, "asset.open", {
        logical_path: "levels/a",
      });
      expect(openA.ok, `asset.open A payload: ${JSON.stringify(openA)}`).toBe(
        true,
      );
      expect(asRecord(openA.asset).logical_path).toBe("levels/a");
      const revisionA = String(openA.revision);
      expect(revisionA, "asset.open A returns a session revision").not.toBe("");

      const openB = await invokeTool(client, frameId, "asset.open", {
        logical_path: "levels/b",
      });
      expect(openB.ok, `asset.open B payload: ${JSON.stringify(openB)}`).toBe(
        true,
      );
      const revisionB = String(openB.revision);
      expect(revisionB).not.toBe(revisionA);

      const created = await invokeTool(
        client,
        frameId,
        "asset.create_tile_layer",
        {
          logical_path: "levels/b",
          layer_id: "tiles",
          name: "Ground",
          tileset_id: "ts1",
          expected_revision: revisionB,
        },
      );
      expect(
        created.ok,
        `asset.create_tile_layer payload: ${JSON.stringify(created)}`,
      ).toBe(true);
      expect(asRecord(created.layer).id).toBe("tiles");
      const revisionAfterCreate = String(created.revision);
      expect(revisionAfterCreate).not.toBe(revisionB);

      const painted = await invokeTool(client, frameId, "asset.paint_tile", {
        logical_path: "levels/b",
        layer_id: "tiles",
        x: 2,
        y: 3,
        tileset_id: "ts1",
        local_index: 7,
        expected_revision: revisionAfterCreate,
        include_snapshot: true,
      });
      expect(
        painted.ok,
        `asset.paint_tile payload: ${JSON.stringify(painted)}`,
      ).toBe(true);
      expect(asRecord(painted.cell)).toEqual({
        layer_id: "tiles",
        x: 2,
        y: 3,
        tileset_id: "ts1",
        local_index: 7,
      });
      const snapshotLayers = asRecord(painted.asset_state).layers as Record<
        string,
        unknown
      >[];
      const snapshotLayer = snapshotLayers.find(
        (layer) => layer.kind === "tile" && layer.id === "tiles",
      );
      expect(snapshotLayer, "snapshot carries the tiles layer").toBeTruthy();
      expect(
        asRecord(asRecord(snapshotLayer).grid)["2,3"],
        "snapshot shows the painted tile at (2,3)",
      ).toEqual({ tileset_id: "ts1", local_index: 7 });
      const revisionAfterPaint = String(painted.revision);

      // Persist through the GUI channel (`asset.save` is not a
      // WebMCP tool): reopening reloads the OPFS body, so the
      // painted cell must be saved before the reopen checks.
      await saveFocusedAsset(page);

      // GUI-side read of the same session (no WebMCP): the Rust
      // lane summary reports the painted cell in B.
      const studio = await bridgeCall(page, "get_level_studio", []);
      expect(studio.ok, `get_level_studio: ${JSON.stringify(studio)}`).toBe(
        true,
      );
      const studioAsset = asRecord(studio.asset);
      expect(studioAsset.logical_path).toBe("levels/b");
      const studioLayers = studioAsset.tile_layers as Record<string, unknown>[];
      expect(
        studioLayers.find((layer) => layer.id === "tiles")?.tile_count,
        "GUI-side Rust read sees one tile in B",
      ).toBe(1);

      // Reopen B through WebMCP: the cell is still there. Reopen A:
      // revision and tile layers are untouched by the B mutations.
      const reopenedB = await invokeTool(client, frameId, "asset.open", {
        logical_path: "levels/b",
      });
      expect(reopenedB.ok).toBe(true);
      const reopenedBLayers = asRecord(reopenedB.asset).tile_layers as Record<
        string,
        unknown
      >[];
      expect(
        reopenedBLayers.find((layer) => layer.id === "tiles")?.tile_count,
        "reopened B still holds the painted tile",
      ).toBe(1);

      const reopenedA = await invokeTool(client, frameId, "asset.open", {
        logical_path: "levels/a",
      });
      expect(reopenedA.ok).toBe(true);
      expect(
        String(reopenedA.revision),
        "A revision unchanged after B mutations",
      ).toBe(revisionA);
      expect(
        asRecord(reopenedA.asset).tile_layers,
        "A gained no tile layer",
      ).toEqual([]);

      // AC3 session change: focus B again, then paint A through
      // the lane; typed session_changed, B untouched.
      await invokeTool(client, frameId, "asset.open", {
        logical_path: "levels/b",
      });
      const wrongSession = await invokeTool(
        client,
        frameId,
        "asset.paint_tile",
        {
          logical_path: "levels/a",
          layer_id: "tiles",
          x: 0,
          y: 0,
          tileset_id: "ts1",
          local_index: 1,
        },
      );
      expect(wrongSession.ok, "wrong-session paint refused").toBe(false);
      expect(asRecord(wrongSession.error).cause).toBe("session_changed");
      expect(asRecord(wrongSession.error).actual_logical_path).toBe("levels/b");

      // AC3 stale revision: the pre-paint revision is caducada.
      const stale = await invokeTool(client, frameId, "asset.paint_tile", {
        logical_path: "levels/b",
        layer_id: "tiles",
        x: 5,
        y: 5,
        tileset_id: "ts1",
        local_index: 2,
        expected_revision: revisionAfterCreate,
      });
      expect(stale.ok, "stale-revision paint refused").toBe(false);
      expect(asRecord(stale.error).cause).toBe("revision_conflict");

      // AC3 permission, identified by channel: describe exposes
      // the permission each level tool would require (the local
      // graphic session holds full authority; enforcement is the
      // MCP server's --read-only gate). `asset.save` stays on the
      // GUI/CLI channel and is never announced here.
      const describedOpen = await invokeTool(client, frameId, "describe", {
        id: "asset.open",
      });
      expect(describedOpen.ok).toBe(true);
      expect(describedOpen.effect).toBe("read");
      expect(describedOpen.required_permission).toBe("project.read");
      expect(describedOpen.webmcp_tool).toBe("asset.open");
      for (const levelTool of [
        "asset.create_tile_layer",
        "asset.paint_tile",
        "asset.erase_tile",
      ]) {
        const described = await invokeTool(client, frameId, "describe", {
          id: levelTool,
        });
        expect(described.ok).toBe(true);
        expect(described.effect).toBe("external-write");
        expect(described.required_permission).toBe("project.external-write");
        expect(described.webmcp_tool).toBe(levelTool);
      }
      expect(
        discovered.has("asset.save"),
        "asset.save stays on the GUI/CLI channel, never announced",
      ).toBe(false);

      // Erase the painted cell with the live revision; reopening B
      // shows the layer empty again.
      const erased = await invokeTool(client, frameId, "asset.erase_tile", {
        logical_path: "levels/b",
        layer_id: "tiles",
        x: 2,
        y: 3,
        expected_revision: revisionAfterPaint,
      });
      expect(
        erased.ok,
        `asset.erase_tile payload: ${JSON.stringify(erased)}`,
      ).toBe(true);
      expect(asRecord(erased.cell).erased).toBe(true);
      await saveFocusedAsset(page);
      const reopenedAfterErase = await invokeTool(
        client,
        frameId,
        "asset.open",
        { logical_path: "levels/b" },
      );
      const afterEraseLayers = asRecord(reopenedAfterErase.asset)
        .tile_layers as Record<string, unknown>[];
      expect(
        afterEraseLayers.find((layer) => layer.id === "tiles")?.tile_count,
        "erased cell stays erased after reopen",
      ).toBe(0);

      expect(
        pageErrors,
        "no page errors during the level WebMCP session",
      ).toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});

/**
 * TASK-795: shared-clip scene — two sprite entities bound to the
 * same `walk` clip definition (one marker), mirroring the GUI
 * clip-rename spec's initial entry (TASK-94).
 */
const ANIM_SCENE = {
  version: "0.1",
  scene_id: "t795-scene",
  name: "t795-scene",
  entities: [
    {
      id: "t795-a",
      name: "ClipA",
      components: [
        { type_id: "editor.Name", values: { name: "ClipA" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: -170, y: 80 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        {
          type_id: "editor.Sprite2D",
          values: {
            asset: "t795-atlas.png",
            color: { r: 1, g: 1, b: 1, a: 1 },
            anchor: "Center",
            clip: "walk",
            clip_auto_play: true,
          },
        },
      ],
    },
    {
      id: "t795-b",
      name: "ClipB",
      components: [
        { type_id: "editor.Name", values: { name: "ClipB" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 170, y: 80 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        {
          type_id: "editor.Sprite2D",
          values: {
            asset: "t795-atlas.png",
            color: { r: 1, g: 1, b: 1, a: 1 },
            anchor: "Center",
            clip: "walk",
            clip_auto_play: false,
          },
        },
      ],
    },
  ],
  animation_clips: [
    {
      name: "walk",
      atlas: "t795-atlas.png",
      frames: [
        { x: 0, y: 0, w: 64, h: 64 },
        { x: 64, y: 0, w: 64, h: 64 },
        { x: 128, y: 0, w: 64, h: 64 },
        { x: 192, y: 0, w: 64, h: 64 },
      ],
      frame_duration_ms: 400,
      loop: true,
      markers: [{ name: "step", elapsed_ms: 400 }],
    },
  ],
};

async function loadAnimScene(page: Page): Promise<void> {
  await page.waitForFunction(
    () =>
      typeof (
        window as unknown as {
          __editorTest__?: { load_scene_json?: unknown };
        }
      ).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    const test = (
      window as unknown as {
        __editorTest__?: { load_scene_json?: (json: string) => unknown };
      }
    ).__editorTest__;
    test?.load_scene_json?.(JSON.stringify(scene));
  }, ANIM_SCENE);
  await expect(page.locator("text=ClipA").first()).toBeVisible({
    timeout: 30_000,
  });
}

/** GUI-side Rust read: clip definitions of the active scene. */
async function bridgeAnimClips(page: Page): Promise<Record<string, unknown>[]> {
  return page.evaluate(() => {
    const test = (
      window as unknown as {
        __editorTest__?: { get_animation_clips?: () => unknown };
      }
    ).__editorTest__;
    const raw = test?.get_animation_clips?.();
    const clips = typeof raw === "string" ? JSON.parse(raw) : raw;
    return (clips ?? []) as Record<string, unknown>[];
  });
}

/** GUI-side Rust read: entity id -> bound Sprite2D clip name. */
async function snapshotAnimBindings(
  page: Page,
): Promise<Record<string, unknown>> {
  return page.evaluate(() => {
    const test = (
      window as unknown as {
        __editorTest__?: { get_scene_snapshot?: () => unknown };
      }
    ).__editorTest__;
    const raw = test?.get_scene_snapshot?.();
    const snap = (typeof raw === "string" ? JSON.parse(raw) : raw) as Record<
      string,
      unknown
    > | null;
    const bindings: Record<string, unknown> = {};
    const entities = (snap?.entities ?? []) as Record<string, unknown>[];
    for (const entity of entities) {
      const components = (entity.components ?? []) as Record<string, unknown>[];
      const sprite = components.find((c) => c.type_id === "editor.Sprite2D");
      const values = (sprite?.values ?? {}) as Record<string, unknown>;
      bindings[String(entity.id)] = values.clip ?? null;
    }
    return bindings;
  });
}

test.describe("WebMCP animation lane (TASK-795)", { tag: ["@full"] }, () => {
  test("sprite clip tools over the real graphic session rename the shared clip only", async ({}, testInfo) => {
    test.setTimeout(600_000);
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
      let toolRegistrations = 0;
      (
        client as unknown as {
          on: (
            event: string,
            handler: (e: { tools: CdpToolInfo[] }) => void,
          ) => void;
        }
      ).on("WebMCP.toolsAdded", (event) => {
        toolRegistrations += 1;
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
      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBe(EXPECTED_TOOL_NAMES_SORTED.length);
      expect(
        discovered.has("anim.clip_list") &&
          discovered.has("anim.clip_upsert") &&
          discovered.has("anim.marker_add") &&
          discovered.has("anim.assign"),
        "four animation tools announced over CDP",
      ).toBe(true);
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe(
        "",
      );
      const registrationsBeforeReload = toolRegistrations;

      // Initial entry shared by every channel: the shared-clip
      // scene loaded through the GUI bridge, read back through the
      // same Rust definitions the Inspector section renders.
      await loadAnimScene(page);
      const guiClipsWalk = await bridgeAnimClips(page);
      expect(
        guiClipsWalk.map((clip) => clip.name),
        "GUI bridge holds the shared walk clip",
      ).toEqual(["walk"]);
      expect(await snapshotAnimBindings(page)).toEqual({
        "t795-a": "walk",
        "t795-b": "walk",
      });

      // ── WebMCP lane (AC1): rename the shared clip ─────────────
      const listed = await invokeTool(client, frameId, "anim.clip_list", {});
      expect(
        listed.ok,
        `anim.clip_list payload: ${JSON.stringify(listed)}`,
      ).toBe(true);
      expect(listed.tool).toBe("anim.clip_list");
      expect(listed.scene_id).toBe("t795-scene");
      const revisionWalk = String(listed.revision);
      expect(
        revisionWalk,
        "anim.clip_list returns a session revision",
      ).not.toBe("");
      const listedClips = listed.clips as Record<string, unknown>[];
      expect(listedClips).toHaveLength(1);
      expect(listedClips[0].name).toBe("walk");
      expect(listedClips[0].markers).toEqual([
        { name: "step", elapsed_ms: 400 },
      ]);
      const walkDefinition = listedClips[0];

      const upserted = await invokeTool(client, frameId, "anim.clip_upsert", {
        clip: { ...walkDefinition, name: "run" },
        expected_scene_id: "t795-scene",
        expected_revision: revisionWalk,
        include_snapshot: true,
      });
      expect(
        upserted.ok,
        `anim.clip_upsert run payload: ${JSON.stringify(upserted)}`,
      ).toBe(true);
      expect(asRecord(upserted.clip).name).toBe("run");
      expect(upserted.previous_clip).toBeNull();
      expect(asRecord(upserted.delta).changed).toEqual(["animation_clips"]);
      expect(upserted.response_mode).toBe("snapshot");
      const snapshotClips = asRecord(upserted.scene_state)
        .animation_clips as Record<string, unknown>[];
      expect(
        snapshotClips.find((clip) => clip.name === "run")?.markers,
        "snapshot shows run with the inherited step marker",
      ).toEqual([{ name: "step", elapsed_ms: 400 }]);
      const revisionRun = String(upserted.revision);
      expect(revisionRun).not.toBe(revisionWalk);

      const marked = await invokeTool(client, frameId, "anim.marker_add", {
        clip_name: "run",
        name: "beat",
        elapsed_ms: 1200,
        expected_scene_id: "t795-scene",
        expected_revision: revisionRun,
      });
      expect(
        marked.ok,
        `anim.marker_add payload: ${JSON.stringify(marked)}`,
      ).toBe(true);
      expect(asRecord(marked.marker)).toEqual({
        name: "beat",
        elapsed_ms: 1200,
      });
      const revisionMarked = String(marked.revision);

      const assignedA = await invokeTool(client, frameId, "anim.assign", {
        entity_id: "t795-a",
        clip_name: "run",
        auto_play: true,
        expected_scene_id: "t795-scene",
        expected_revision: revisionMarked,
      });
      expect(
        assignedA.ok,
        `anim.assign a payload: ${JSON.stringify(assignedA)}`,
      ).toBe(true);
      expect(assignedA.clip).toBe("run");
      expect(assignedA.previous_clip).toBe("walk");
      const revisionA = String(assignedA.revision);

      const assignedB = await invokeTool(client, frameId, "anim.assign", {
        entity_id: "t795-b",
        clip_name: "run",
        auto_play: false,
        expected_scene_id: "t795-scene",
        expected_revision: revisionA,
        include_snapshot: true,
      });
      expect(
        assignedB.ok,
        `anim.assign b payload: ${JSON.stringify(assignedB)}`,
      ).toBe(true);
      expect(assignedB.clip).toBe("run");
      const revisionFinal = String(assignedB.revision);
      expect(revisionFinal).not.toBe(revisionA);

      // GUI-side reads of the same session (no WebMCP): the Rust
      // bridge definitions and snapshot bindings show the rename.
      const guiClipsAfter = await bridgeAnimClips(page);
      const guiRun = guiClipsAfter.find((clip) => clip.name === "run");
      expect(guiRun?.markers, "GUI read sees run with both markers").toEqual([
        { name: "step", elapsed_ms: 400 },
        { name: "beat", elapsed_ms: 1200 },
      ]);
      await expect
        .poll(() => snapshotAnimBindings(page), { timeout: 15_000 })
        .toEqual({ "t795-a": "run", "t795-b": "run" });

      // ── AC2/AC3: typed errors confront GUI/MCP vocabulary ─────
      const stale = await invokeTool(client, frameId, "anim.marker_add", {
        clip_name: "run",
        name: "late",
        elapsed_ms: 100,
        expected_scene_id: "t795-scene",
        expected_revision: revisionRun,
      });
      expect(stale.ok, "stale-revision marker_add refused").toBe(false);
      expect(asRecord(stale.error).cause).toBe("revision_conflict");
      expect(asRecord(stale.error).expected_revision).toBe(revisionRun);
      expect(asRecord(stale.error).actual_revision).toBe(revisionFinal);

      const wrongSession = await invokeTool(client, frameId, "anim.assign", {
        entity_id: "t795-a",
        clip_name: "walk",
        expected_scene_id: "other-scene",
        expected_revision: revisionFinal,
      });
      expect(wrongSession.ok, "wrong-session assign refused").toBe(false);
      expect(asRecord(wrongSession.error).cause).toBe("session_changed");
      expect(asRecord(wrongSession.error).actual_scene_id).toBe("t795-scene");

      const unknownClip = await invokeTool(client, frameId, "anim.marker_add", {
        clip_name: "ghost",
        name: "beat",
        elapsed_ms: 100,
        expected_scene_id: "t795-scene",
        expected_revision: revisionFinal,
      });
      expect(unknownClip.ok, "unknown-clip marker_add refused").toBe(false);
      expect(asRecord(unknownClip.error).cause).toBe("not_found");
      expect(asRecord(unknownClip.error).message).toBe(
        "scene not found: ghost",
      );

      const outsideCycle = await invokeTool(
        client,
        frameId,
        "anim.marker_add",
        {
          clip_name: "run",
          name: "late",
          elapsed_ms: 1600,
          expected_scene_id: "t795-scene",
          expected_revision: revisionFinal,
        },
      );
      expect(outsideCycle.ok, "outside-cycle marker_add refused").toBe(false);
      expect(asRecord(outsideCycle.error).cause).toBe("invalid_input");
      expect(String(asRecord(outsideCycle.error).message)).toContain(
        "outside the clip cycle (1600 ms)",
      );

      // Nothing refused above mutated the document.
      const afterRefusals = await invokeTool(
        client,
        frameId,
        "anim.clip_list",
        {},
      );
      expect(afterRefusals.ok).toBe(true);
      expect(
        String(afterRefusals.revision),
        "revision unchanged after refusals",
      ).toBe(revisionFinal);
      expect(await snapshotAnimBindings(page)).toEqual({
        "t795-a": "run",
        "t795-b": "run",
      });

      // AC3 permission, identified by channel: describe exposes
      // the permission each animation tool would require (the
      // local graphic session holds full authority; enforcement
      // is the MCP server's --read-only gate). clip_remove,
      // clip_rename and marker_remove stay on the GUI/CLI/MCP
      // channel and are never announced here.
      const describedList = await invokeTool(client, frameId, "describe", {
        id: "anim.clip_list",
      });
      expect(describedList.ok).toBe(true);
      expect(describedList.effect).toBe("read");
      expect(describedList.required_permission).toBe("project.read");
      expect(describedList.webmcp_tool).toBe("anim.clip_list");
      for (const animTool of [
        "anim.clip_upsert",
        "anim.marker_add",
        "anim.assign",
      ]) {
        const described = await invokeTool(client, frameId, "describe", {
          id: animTool,
        });
        expect(described.ok).toBe(true);
        expect(described.effect).toBe("external-write");
        expect(described.required_permission).toBe("project.external-write");
        expect(described.webmcp_tool).toBe(animTool);
      }
      expect(
        discovered.has("anim.clip_remove") ||
          discovered.has("anim.clip_rename") ||
          discovered.has("anim.marker_remove"),
        "clip_remove/clip_rename/marker_remove stay on GUI/CLI/MCP channels",
      ).toBe(false);

      // ── AC1 persistence: GUI save channel + full reload ───────
      await page.evaluate(async () => {
        await (
          window as unknown as {
            __editorTest__: { save_scene: (name: string) => Promise<unknown> };
          }
        ).__editorTest__.save_scene("t795-scene");
      });
      await page.reload();
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.waitForFunction(
        () =>
          typeof (
            window as unknown as {
              __editorTest__?: {
                load_scene?: unknown;
                load_project?: unknown;
                get_animation_clips?: unknown;
              };
            }
          ).__editorTest__?.load_scene === "function" &&
          typeof (
            window as unknown as {
              __editorTest__?: { load_project?: unknown };
            }
          ).__editorTest__?.load_project === "function" &&
          typeof (
            window as unknown as {
              __editorTest__?: { get_animation_clips?: unknown };
            }
          ).__editorTest__?.get_animation_clips === "function",
        undefined,
        { timeout: WASM_LOAD_TIMEOUT },
      );
      await page.evaluate(async () => {
        await (
          window as unknown as {
            __editorTest__: { load_project: () => Promise<unknown> };
          }
        ).__editorTest__.load_project();
      });
      await page.evaluate(async () => {
        await (
          window as unknown as {
            __editorTest__: { load_scene: (name: string) => Promise<unknown> };
          }
        ).__editorTest__.load_scene("t795-scene");
      });
      await page.waitForTimeout(2500);

      const guiClipsReloaded = await bridgeAnimClips(page);
      const reloadedRun = guiClipsReloaded.find((clip) => clip.name === "run");
      expect(
        reloadedRun?.markers,
        "run markers survive save + reload (GUI read)",
      ).toEqual([
        { name: "step", elapsed_ms: 400 },
        { name: "beat", elapsed_ms: 1200 },
      ]);
      await expect
        .poll(() => snapshotAnimBindings(page), { timeout: 15_000 })
        .toEqual({ "t795-a": "run", "t795-b": "run" });

      // The re-registered adapter answers on the reloaded frame.
      await expect
        .poll(() => toolRegistrations, { timeout: 30_000 })
        .toBeGreaterThan(registrationsBeforeReload);
      const relisted = await invokeTool(client, frameId, "anim.clip_list", {});
      expect(
        relisted.ok,
        `anim.clip_list after reload payload: ${JSON.stringify(relisted)}`,
      ).toBe(true);
      expect(relisted.scene_id).toBe("t795-scene");
      const relistedRun = (relisted.clips as Record<string, unknown>[]).find(
        (clip) => clip.name === "run",
      );
      expect(
        relistedRun?.markers,
        "run markers survive save + reload (WebMCP read)",
      ).toEqual([
        { name: "step", elapsed_ms: 400 },
        { name: "beat", elapsed_ms: 1200 },
      ]);

      expect(
        pageErrors,
        "no page errors during the animation WebMCP session",
      ).toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});
/**
 * TASK-797: two-actor scene for the bound-rule tick proof — the
 * actor receives the binding, the bystander must stay untouched.
 */
const LOGIC_SCENE = {
  version: "0.1",
  scene_id: "t797-scene",
  name: "WebMCP Logic Scene",
  entities: [
    {
      id: "t797-actor",
      name: "MoveActor",
      components: [
        { type_id: "editor.Name", values: { name: "MoveActor" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
    {
      id: "t797-bystander",
      name: "Bystander",
      components: [
        { type_id: "editor.Name", values: { name: "Bystander" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 50, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
      ],
    },
  ],
};

const LOGIC_ACTOR = "t797-actor";
const LOGIC_BYSTANDER = "t797-bystander";
const LOGIC_GRAPH_PATH = "logic/move797";
const LOGIC_GRAPH_ASSET = "lga_t797_move";
const LOGIC_OTHER_PATH = "logic/other797";
const LOGIC_OTHER_ASSET = "lga_t797_other";

const ADD_SENSOR_CMD = JSON.stringify({
  type: "AddNode",
  node_id: "sensor_move_right",
  role: "sensor",
  node_type_id: "sensor.key_pressed",
  field_values: { key: "ArrowRight" },
  controller_id: null,
});
const ADD_ACTUATOR_CMD = JSON.stringify({
  type: "AddNode",
  node_id: "actuator_move_right",
  role: "actuator",
  node_type_id: "actuator.set_velocity",
  field_values: { direction: "right", speed: 220 },
  controller_id: null,
});
const CONNECT_CMD = JSON.stringify({
  type: "ConnectPorts",
  from_node: "sensor_move_right",
  from_port: "pressed",
  to_node: "actuator_move_right",
  to_port: "trigger",
});

async function loadLogicScene(page: Page): Promise<void> {
  await page.waitForFunction(
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    const test = (
      window as unknown as {
        __editorTest__?: { load_scene_json?: (json: string) => unknown };
      }
    ).__editorTest__;
    test?.load_scene_json?.(JSON.stringify(scene));
  }, LOGIC_SCENE);
  await expect(page.locator("text=MoveActor").first()).toBeVisible({
    timeout: 30_000,
  });
}

/**
 * TASK-797: GUI-side snapshot read — entity id -> its
 * editor.LogicBinding values (or null when unbound).
 */
async function snapshotLogicBindings(
  page: Page,
): Promise<Record<string, unknown>> {
  return page.evaluate(() => {
    const test = (
      window as unknown as {
        __editorTest__?: { get_scene_snapshot?: () => unknown };
      }
    ).__editorTest__;
    const raw = test?.get_scene_snapshot?.();
    const snap = (typeof raw === "string" ? JSON.parse(raw) : raw) as Record<
      string,
      unknown
    > | null;
    const bindings: Record<string, unknown> = {};
    const entities = (snap?.entities ?? []) as Record<string, unknown>[];
    for (const entity of entities) {
      const components = (entity.components ?? []) as Record<string, unknown>[];
      const binding = components.find(
        (c) => c.type_id === "editor.LogicBinding",
      );
      bindings[String(entity.id)] = binding?.values ?? null;
    }
    return bindings;
  });
}

test.describe("WebMCP logic lane (TASK-797)", { tag: ["@full"] }, () => {
  test("logic tools over the real graphic session move only the bound actor at the fixed tick", async ({}, testInfo) => {
    test.setTimeout(600_000);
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
      await expect
        .poll(() => discovered.size, { timeout: 30_000 })
        .toBe(EXPECTED_TOOL_NAMES_SORTED.length);
      expect(
        discovered.has("logic.open") &&
          discovered.has("logic.validate") &&
          discovered.has("logic.apply_command") &&
          discovered.has("logic.bind"),
        "four logic tools announced over CDP",
      ).toBe(true);
      expect(frameId, "toolsAdded carries a frameId for invocation").not.toBe(
        "",
      );

      // Initial entry shared by every channel: the two-actor
      // scene plus one empty user graph created through the GUI
      // bridge (the production create channel).
      await loadLogicScene(page);
      const createdGraph = await bridgeCall(page, "create_logic_graph_asset", [
        LOGIC_GRAPH_ASSET,
        LOGIC_GRAPH_PATH,
      ]);
      expect(
        createdGraph.asset_id,
        `GUI create graph: ${JSON.stringify(createdGraph)}`,
      ).toBe(LOGIC_GRAPH_ASSET);
      expect(await snapshotLogicBindings(page)).toEqual({
        [LOGIC_ACTOR]: null,
        [LOGIC_BYSTANDER]: null,
      });

      // ── WebMCP lane (AC1): open, author, validate, bind ─────
      const opened = await invokeTool(client, frameId, "logic.open", {
        logical_path: LOGIC_GRAPH_PATH,
      });
      expect(opened.ok, `logic.open payload: ${JSON.stringify(opened)}`).toBe(
        true,
      );
      expect(opened.tool).toBe("logic.open");
      expect(asRecord(opened.graph).asset_id).toBe(LOGIC_GRAPH_ASSET);
      expect(asRecord(opened.graph).logical_path).toBe(LOGIC_GRAPH_PATH);
      expect(asRecord(opened.graph).node_count).toBe(0);
      const graphRev0 = String(opened.graph_revision);
      expect(graphRev0, "logic.open returns a graph revision").not.toBe("");
      expect(opened.scene_id).toBe("t797-scene");
      const sceneRev0 = String(opened.scene_revision);
      expect(sceneRev0, "logic.open returns a scene revision").not.toBe("");

      const missingOpen = await invokeTool(client, frameId, "logic.open", {
        logical_path: "logic/nope797",
      });
      expect(missingOpen.ok, "logic.open missing path refused").toBe(false);
      expect(asRecord(missingOpen.error).cause).toBe("not_found");
      expect(asRecord(missingOpen.error).message).toBe(
        "scene not found: logic_graphs/logic/nope797.logic.json",
      );

      // AC3 session change (before any edit lands): focus another
      // graph through the GUI bridge, then apply to the first —
      // typed session_changed, nothing mutated. Reopen A (still
      // the empty OPFS body) to continue the flow.
      await bridgeCall(page, "create_logic_graph_asset", [
        LOGIC_OTHER_ASSET,
        LOGIC_OTHER_PATH,
      ]);
      const wrongSession = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        { logical_path: LOGIC_GRAPH_PATH, command_json: ADD_SENSOR_CMD },
      );
      expect(wrongSession.ok, "wrong-session apply refused").toBe(false);
      expect(asRecord(wrongSession.error).cause).toBe("session_changed");
      expect(asRecord(wrongSession.error).actual_logical_path).toBe(
        LOGIC_OTHER_PATH,
      );
      const reopened = await invokeTool(client, frameId, "logic.open", {
        logical_path: LOGIC_GRAPH_PATH,
      });
      expect(reopened.ok, "reopen A after switch ok").toBe(true);
      expect(String(reopened.graph_revision)).toBe(graphRev0);

      const appliedSensor = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        {
          logical_path: LOGIC_GRAPH_PATH,
          command_json: ADD_SENSOR_CMD,
          expected_revision: graphRev0,
          include_snapshot: true,
        },
      );
      expect(
        appliedSensor.ok,
        `apply sensor payload: ${JSON.stringify(appliedSensor)}`,
      ).toBe(true);
      expect(appliedSensor.tool).toBe("logic.apply_command");
      expect(appliedSensor.logical_path).toBe(LOGIC_GRAPH_PATH);
      expect(asRecord(appliedSensor.inverse).type).toBe("RemoveNode");
      const sensorNodes = asRecord(appliedSensor.graph_state).nodes as Record<
        string,
        unknown
      >[];
      expect(
        sensorNodes.find((node) => node.node_id === "sensor_move_right"),
        "snapshot carries the sensor node",
      ).toBeTruthy();
      const graphRev1 = String(appliedSensor.revision);
      expect(graphRev1).not.toBe(graphRev0);

      // Duplicate node: typed already_exists with the native
      // service message (AC2 shared projection).
      const duplicate = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        {
          logical_path: LOGIC_GRAPH_PATH,
          command_json: ADD_SENSOR_CMD,
          expected_revision: graphRev1,
        },
      );
      expect(duplicate.ok, "duplicate apply refused").toBe(false);
      expect(asRecord(duplicate.error).cause).toBe("already_exists");
      expect(asRecord(duplicate.error).message).toBe(
        "scene already exists: sensor_move_right",
      );

      const appliedActuator = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        {
          logical_path: LOGIC_GRAPH_PATH,
          command_json: ADD_ACTUATOR_CMD,
          expected_revision: graphRev1,
        },
      );
      expect(appliedActuator.ok, "apply actuator ok").toBe(true);
      const graphRev2 = String(appliedActuator.revision);

      const appliedEdge = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        {
          logical_path: LOGIC_GRAPH_PATH,
          command_json: CONNECT_CMD,
          expected_revision: graphRev2,
          include_snapshot: true,
        },
      );
      expect(appliedEdge.ok, "apply edge ok").toBe(true);
      const graphRev3 = String(appliedEdge.revision);
      expect(
        asRecord(appliedEdge.graph_state).edges,
        "snapshot carries the pressed->trigger edge",
      ).toHaveLength(1);

      const validated = await invokeTool(client, frameId, "logic.validate", {
        logical_path: LOGIC_GRAPH_PATH,
      });
      expect(
        validated.ok,
        `validate payload: ${JSON.stringify(validated)}`,
      ).toBe(true);
      expect(validated.valid).toBe(true);
      expect(validated.issues).toEqual([]);
      expect(validated.asset_id).toBe(LOGIC_GRAPH_ASSET);

      // GUI-side read of the same session (no WebMCP): the Logic
      // Graph editor's own bridge read shows the authored rule.
      const guiGraph = await bridgeCall(page, "get_logic_graph", []);
      const guiNodes = guiGraph.nodes as Record<string, unknown>[];
      const guiEdges = guiGraph.edges as Record<string, unknown>[];
      expect(guiNodes.map((node) => node.node_id)).toEqual([
        "sensor_move_right",
        "actuator_move_right",
      ]);
      expect(guiEdges).toHaveLength(1);

      // AC3 stale graph revision: caducada, nothing applied.
      const staleApply = await invokeTool(
        client,
        frameId,
        "logic.apply_command",
        {
          logical_path: LOGIC_GRAPH_PATH,
          command_json: ADD_SENSOR_CMD,
          expected_revision: graphRev1,
        },
      );
      expect(staleApply.ok, "stale apply refused").toBe(false);
      expect(asRecord(staleApply.error).cause).toBe("revision_conflict");
      expect(asRecord(staleApply.error).expected_revision).toBe(graphRev1);
      expect(asRecord(staleApply.error).actual_revision).toBe(graphRev3);
      const studioAfterStale = await bridgeCall(page, "get_logic_studio", []);
      expect(asRecord(studioAfterStale.graph).node_count).toBe(2);
      expect(asRecord(studioAfterStale.graph).edge_count).toBe(1);
      expect(String(studioAfterStale.graph_revision)).toBe(graphRev3);

      // AC3 bind guards: wrong scene session and stale scene
      // revision refuse without binding anything.
      const wrongSceneBind = await invokeTool(client, frameId, "logic.bind", {
        entity_id: LOGIC_ACTOR,
        logical_path: LOGIC_GRAPH_PATH,
        expected_scene_id: "other-scene",
        expected_revision: sceneRev0,
      });
      expect(wrongSceneBind.ok, "wrong-scene bind refused").toBe(false);
      expect(asRecord(wrongSceneBind.error).cause).toBe("session_changed");
      expect(asRecord(wrongSceneBind.error).actual_scene_id).toBe("t797-scene");

      const staleBind = await invokeTool(client, frameId, "logic.bind", {
        entity_id: LOGIC_ACTOR,
        logical_path: LOGIC_GRAPH_PATH,
        expected_scene_id: "t797-scene",
        expected_revision: "rev-stale",
      });
      expect(staleBind.ok, "stale-scene bind refused").toBe(false);
      expect(asRecord(staleBind.error).cause).toBe("revision_conflict");
      expect(await snapshotLogicBindings(page)).toEqual({
        [LOGIC_ACTOR]: null,
        [LOGIC_BYSTANDER]: null,
      });

      // AC1 bind: the rule lands on the actor only.
      const bound = await invokeTool(client, frameId, "logic.bind", {
        entity_id: LOGIC_ACTOR,
        logical_path: LOGIC_GRAPH_PATH,
        expected_scene_id: "t797-scene",
        expected_revision: sceneRev0,
        include_snapshot: true,
      });
      expect(bound.ok, `bind payload: ${JSON.stringify(bound)}`).toBe(true);
      expect(bound.tool).toBe("logic.bind");
      expect(bound.scene_id).toBe("t797-scene");
      const boundValues = asRecord(asRecord(bound.component).values);
      expect(boundValues.asset_id).toBe(LOGIC_GRAPH_ASSET);
      expect(boundValues.version).toBe(1);
      expect(bound.previous_component).toBeNull();
      const boundSceneRevision = String(bound.revision);
      expect(boundSceneRevision).not.toBe(sceneRev0);
      const boundEntities = asRecord(bound.scene_state).entities as Record<
        string,
        unknown
      >[];
      const boundActor = boundEntities.find(
        (entity) => entity.id === LOGIC_ACTOR,
      );
      const boundBystander = boundEntities.find(
        (entity) => entity.id === LOGIC_BYSTANDER,
      );
      expect(
        (asRecord(boundActor).components as Record<string, unknown>[]).some(
          (c) => c.type_id === "editor.LogicBinding",
        ),
        "snapshot shows the binding on the actor",
      ).toBe(true);
      expect(
        (asRecord(boundBystander).components as Record<string, unknown>[]).some(
          (c) => c.type_id === "editor.LogicBinding",
        ),
        "snapshot shows no binding on the bystander",
      ).toBe(false);

      // GUI-side snapshot read agrees: actor bound, bystander not.
      await expect
        .poll(() => snapshotLogicBindings(page), { timeout: 15_000 })
        .toEqual({
          [LOGIC_ACTOR]: { asset_id: LOGIC_GRAPH_ASSET, version: 1 },
          [LOGIC_BYSTANDER]: null,
        });

      // AC1 fixed tick (GUI-side Rust read, same interpreter and
      // bus as Play): held ArrowRight decides velocity_x=220 for
      // the bound actor only; idle decides nothing; the
      // bystander's tick evaluates nothing at all.
      const tickHeld = await bridgeCall(page, "logic_studio_tick", [
        LOGIC_ACTOR,
        JSON.stringify(["ArrowRight"]),
      ]);
      expect(tickHeld.ok, `tick held: ${JSON.stringify(tickHeld)}`).toBe(true);
      expect(tickHeld.bound).toBe(true);
      expect(tickHeld.asset_id).toBe(LOGIC_GRAPH_ASSET);
      const heldOutputs = tickHeld.outputs as Record<string, unknown>[];
      expect(
        heldOutputs.some(
          (output) => output.field === "velocity_x" && output.value === 220,
        ),
        "held ArrowRight decides velocity_x=220 at the fixed tick",
      ).toBe(true);

      const tickIdle = await bridgeCall(page, "logic_studio_tick", [
        LOGIC_ACTOR,
        "[]",
      ]);
      expect(tickIdle.ok).toBe(true);
      expect(
        (tickIdle.outputs as Record<string, unknown>[]).some(
          (output) => output.field === "velocity_x" && output.value === 220,
        ),
        "idle tick decides no rightward motion",
      ).toBe(false);

      const tickBystander = await bridgeCall(page, "logic_studio_tick", [
        LOGIC_BYSTANDER,
        JSON.stringify(["ArrowRight"]),
      ]);
      expect(tickBystander.ok).toBe(true);
      expect(tickBystander.bound).toBe(false);
      expect(tickBystander.outputs).toEqual([]);

      // AC3 permission, identified by channel: describe exposes
      // the permission each logic tool would require (the local
      // graphic session holds full authority; enforcement is the
      // MCP server's --read-only gate). The remaining logic ops
      // stay on the GUI/CLI/MCP channels and are never announced.
      const describedOpen = await invokeTool(client, frameId, "describe", {
        id: "logic.open",
      });
      expect(describedOpen.ok).toBe(true);
      expect(describedOpen.effect).toBe("read");
      expect(describedOpen.required_permission).toBe("project.read");
      expect(describedOpen.webmcp_tool).toBe("logic.open");
      const describedValidate = await invokeTool(client, frameId, "describe", {
        id: "logic.validate",
      });
      expect(describedValidate.ok).toBe(true);
      expect(describedValidate.effect).toBe("read");
      expect(describedValidate.required_permission).toBe("project.read");
      expect(describedValidate.webmcp_tool).toBe("logic.validate");
      for (const logicTool of ["logic.apply_command", "logic.bind"]) {
        const described = await invokeTool(client, frameId, "describe", {
          id: logicTool,
        });
        expect(described.ok).toBe(true);
        expect(described.effect).toBe("external-write");
        expect(described.required_permission).toBe("project.external-write");
        expect(described.webmcp_tool).toBe(logicTool);
      }
      for (const absent of [
        "logic.create",
        "logic.list",
        "logic.node_types",
        "logic.add_node",
        "logic.remove_node",
        "logic.set_node_field",
        "logic.connect",
        "logic.disconnect",
        "logic.unbind",
      ]) {
        expect(
          discovered.has(absent),
          `${absent} stays on GUI/CLI/MCP channels`,
        ).toBe(false);
      }

      expect(
        pageErrors,
        "no page errors during the logic WebMCP session",
      ).toEqual([]);
      await context.close();
    } finally {
      await browser.close();
    }
  });
});
