/**
 * task810-entity-create-parity — TASK-810 acceptance evidence.
 *
 * AC1: the initial components of "Add entity" are resolved in Rust
 * (composition + schema defaults); no TypeScript copy of defaults
 * and no sample GUI entity inspection. `entity.templates` exposes
 * the canonical composition on every surface.
 *
 * AC2: from empty copies, creating an entity through the GUI
 * (Add Entity button), through the real WebMCP CDP surface
 * (`entity.create {template: "visible"}`) and through the native
 * `editor-scene-cli entity-create --template visible` yields the
 * same schema and complete values — ignoring only the entity id and
 * the user-facing name. Each copy is reopened (GUI save + reload +
 * Load Project; CLI fresh process `entity-get`) and compared again.
 *
 * AC3: the historical minimal invocation keeps its contract
 * (no components), an invalid component is rejected before any
 * write (no partial entity), a `Completed` WebMCP response carrying
 * `ok: false` fails this spec's helper, and declarative creation
 * costs one history entry / one undo (not two component adds).
 *
 * Binary resolution (TASK-385): $CHROME_151_PATH override, then the
 * pinned Chrome 151 path. When absent the browser lane declares an
 * environmental NOT_RUN annotation + skip (never a silent PASS).
 *
 * Run focally (own port 53810; shared :5173 untouched):
 *   cd frontend && npx playwright test \
 *     tests/task810-entity-create-parity.spec.ts \
 *     --config=playwright.task810.config.ts --workers=1
 * The CLI lane needs editor-scene-cli built or $EDITOR_SCENE_CLI set.
 *
 * @full-equivalent — needs the WASM engine via the dev server.
 */

import {
  test,
  expect,
  chromium,
  type Page,
  type TestInfo,
} from "@playwright/test";
import { spawnSync } from "node:child_process";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  loadProjectViaUi,
  saveSceneViaUi,
  snapshot as snapshotCanonical,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const INVOKE_TIMEOUT = 30_000;
const WEBMCP_FLAGS = [
  "--enable-features=WebMCP,DevToolsWebMCPSupport",
  "--enable-webmcp-testing",
];
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const CHROME_151 = path.join(
  os.homedir(),
  ".cache/ms-playwright/chromium-1234/chrome-linux64/chrome",
);

interface ComponentLike {
  type_id: string;
  values?: Record<string, unknown>;
}
interface EntityLike {
  id?: string;
  name?: string;
  components?: ComponentLike[];
}
interface TemplateLike {
  id: string;
  description?: string;
  components?: ComponentLike[];
}
interface CdpToolInfo {
  name: string;
  frameId?: string;
}
interface LogState {
  size: number;
  cursor: number;
  can_undo: boolean;
  can_redo: boolean;
}

type WebMcpClient = Awaited<
  ReturnType<
    Awaited<ReturnType<typeof chromium.launch>>["newContext"]
  >["newCDPSession"]
>;

/** $CHROME_151_PATH override, then the pinned chromium-1234 path. */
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
    `and pinned path ${CHROME_151}); no automatic substitution with other ` +
    "chromium builds — newer builds expose document.modelContext and work " +
    "when pointed at explicitly via $CHROME_151_PATH (TASK-589)";
  testInfo.annotations.push({ type: "NOT_RUN", description: reason });
  console.log(reason);
  test.skip(true, reason);
  return null;
}

// ── normalization: ignore only ids and the user-facing name ─────────

function normalizedComponents(
  source: EntityLike | TemplateLike,
): ComponentLike[] {
  return [...(source.components ?? [])]
    .map((c) => ({ type_id: c.type_id, values: c.values ?? {} }))
    .sort((a, b) => a.type_id.localeCompare(b.type_id));
}

// ── native editor-scene-cli adapter lane ────────────────────────────

function resolveSceneCli(): string {
  const candidates = [
    process.env.EDITOR_SCENE_CLI,
    path.join(REPO, "target/debug/editor-scene-cli"),
    path.join(REPO, "target/release/editor-scene-cli"),
  ].filter((p): p is string => !!p);
  for (const p of candidates) if (fs.existsSync(p)) return p;
  throw new Error(
    "editor-scene-cli binary not found; build with " +
      "`cargo build --bin editor-scene-cli` or set EDITOR_SCENE_CLI",
  );
}

interface CliOutcome {
  status: number | null;
  stdout: string;
  stderr: string;
  json: Record<string, unknown> | null;
}

function runCli(argv: string[]): CliOutcome {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  let json: Record<string, unknown> | null = null;
  // Success envelopes go to stdout; typed CLI errors go to stderr.
  for (const stream of [r.stdout ?? "", r.stderr ?? ""]) {
    for (const line of stream.split("\n")) {
      try {
        const parsed = JSON.parse(line) as Record<string, unknown>;
        if (parsed && typeof parsed === "object" && "ok" in parsed)
          json = parsed;
      } catch {
        /* keep scanning for the envelope line */
      }
    }
  }
  return {
    status: r.status,
    stdout: r.stdout ?? "",
    stderr: r.stderr ?? "",
    json,
  };
}

function cliOk(argv: string[]): Record<string, unknown> {
  const out = runCli(argv);
  expect(
    out.status,
    `editor-scene-cli ${argv[0]} exit 0 (stderr: ${out.stderr.slice(0, 300)})`,
  ).toBe(0);
  expect(
    out.json?.ok,
    `editor-scene-cli ${argv[0]} envelope ok:true: ${out.stdout.slice(0, 300)}`,
  ).toBe(true);
  return out.json as Record<string, unknown>;
}

/** Create the canonical visible starter entity from an empty CLI copy. */
function cliVisibleComponentsFromEmptyCopy(): ComponentLike[] {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "task810-cli-"));
  const scene = "scenes/main.scene.json";
  cliOk([
    "create",
    "--project-dir",
    dir,
    "--path",
    scene,
    "--scene-id",
    "main",
    "--name",
    "Main",
  ]);
  const created = cliOk([
    "entity-create",
    "--project-dir",
    dir,
    "--path",
    scene,
    "--id",
    "starter",
    "--name",
    "Starter",
    "--template",
    "visible",
  ]);
  const reopened = cliOk([
    "entity-get",
    "--project-dir",
    dir,
    "--path",
    scene,
    "--id",
    "starter",
  ]);
  const createdComponents = normalizedComponents(
    (created.entity as EntityLike) ?? {},
  );
  const reopenedComponents = normalizedComponents(
    (reopened.entity as EntityLike) ?? {},
  );
  expect(
    reopenedComponents,
    "CLI reopen (fresh process entity-get) preserves the same components",
  ).toEqual(createdComponents);
  return createdComponents;
}

// ── WebMCP CDP invocation helpers ───────────────────────────────────

function invokeToolRaw(
  client: WebMcpClient,
  frameId: string,
  toolName: string,
  input: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  return new Promise((resolve, reject) => {
    let settled = false;
    const timer = setTimeout(() => {
      settled = true;
      reject(new Error(`invokeTool ${toolName} timed out`));
    }, INVOKE_TIMEOUT);
    let invocationId: string | undefined;
    client.on(
      "WebMCP.toolResponded" as never,
      ((event: {
        invocationId?: string;
        status?: string;
        output?: { content?: Array<{ type: string; text: string }> };
      }) => {
        if (settled) return;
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
      }) as never,
    );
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

/**
 * TASK-810 AC3: a `Completed` response carrying `ok: false` is a
 * failure — never read as success just because the transport
 * completed.
 */
function assertToolOk(
  tool: string,
  payload: Record<string, unknown>,
): Record<string, unknown> {
  if (payload?.ok !== true) {
    throw new Error(
      `tool ${tool} completed with ok=false: ${JSON.stringify(payload)}`,
    );
  }
  return payload;
}

async function invokeToolOk(
  client: WebMcpClient,
  frameId: string,
  toolName: string,
  input: Record<string, unknown>,
): Promise<Record<string, unknown>> {
  return assertToolOk(
    toolName,
    await invokeToolRaw(client, frameId, toolName, input),
  );
}

// ── editor session helpers ──────────────────────────────────────────

async function bootEditorPage(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
}

async function sceneEntities(page: Page): Promise<EntityLike[]> {
  const snap = await snapshotCanonical(page);
  return ((snap as unknown as { entities?: EntityLike[] }).entities ??
    []) as EntityLike[];
}

async function logState(page: Page): Promise<LogState> {
  return page.evaluate(() => {
    const raw = (
      window as unknown as {
        __editorTest__: { get_log_state: () => unknown };
      }
    ).__editorTest__.get_log_state();
    return (typeof raw === "string" ? JSON.parse(raw) : raw) as LogState;
  });
}

function findComponent(
  components: ComponentLike[],
  typeId: string,
): ComponentLike | undefined {
  return components.find((c) => c.type_id === typeId);
}

// ── Tests ───────────────────────────────────────────────────────────

test.describe("TASK-810 entity creation templates and parity", () => {
  test("native CLI: templates discovery, template create, minimal contract, invalid component, reopen", async () => {
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "task810-cli-"));
    const scene = "scenes/main.scene.json";
    const projectDir = ["--project-dir", dir];

    cliOk([
      "create",
      ...projectDir,
      "--path",
      scene,
      "--scene-id",
      "main",
      "--name",
      "Main",
    ]);

    // AC1: Rust resolves composition + defaults; no sample entity needed.
    const templates = cliOk(["entity-templates", ...projectDir]);
    const listed = templates.templates as TemplateLike[];
    expect(templates.count).toBe(2);
    expect(listed.map((t) => t.id)).toEqual(["empty", "visible"]);
    const visible = listed.find((t) => t.id === "visible") as TemplateLike;
    expect(visible.components?.map((c) => c.type_id)).toEqual([
      "editor.Transform2D",
      "editor.Sprite2D",
    ]);

    // Template create = the canonical composition, materialized values.
    const created = cliOk([
      "entity-create",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "starter",
      "--name",
      "Starter",
      "--template",
      "visible",
    ]);
    const createdComponents = normalizedComponents(
      created.entity as EntityLike,
    );
    expect(createdComponents).toEqual(normalizedComponents(visible));

    // Reopen in a new process.
    const reopened = cliOk([
      "entity-get",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "starter",
    ]);
    expect(normalizedComponents(reopened.entity as EntityLike)).toEqual(
      createdComponents,
    );

    // AC3: minimal historical invocation keeps its contract (no components).
    const bare = cliOk([
      "entity-create",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "bare",
      "--name",
      "Bare",
    ]);
    expect((bare.entity as EntityLike).components ?? []).toEqual([]);

    // template + components are mutually exclusive; nothing is written.
    const conflict = runCli([
      "entity-create",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "conflict",
      "--name",
      "Conflict",
      "--template",
      "visible",
      "--components",
      "[]",
    ]);
    expect(conflict.status).not.toBe(0);
    expect((conflict.json?.error as Record<string, unknown>)?.code).toBe(
      "invalid_input",
    );

    // Unknown template id rejects typed with a descriptive message.
    const unknownTemplate = runCli([
      "entity-create",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "unknown",
      "--name",
      "Unknown",
      "--template",
      "nope",
    ]);
    expect(unknownTemplate.status).not.toBe(0);
    const unknownError = unknownTemplate.json?.error as Record<string, unknown>;
    expect(unknownError?.code).toBe("invalid_input");
    expect(String(unknownError?.message)).toContain(
      "Unknown entity template: nope",
    );

    // AC3: invalid component rejects typed without partial write.
    const beforeBad = cliOk(["entity-list", ...projectDir, "--path", scene]);
    const bad = runCli([
      "entity-create",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "ghost",
      "--name",
      "Ghost",
      "--components",
      JSON.stringify([{ type_id: "editor.Nope", values: {} }]),
    ]);
    expect(bad.status).not.toBe(0);
    const badError = bad.json?.error as Record<string, unknown>;
    expect(badError?.code).toBe("invalid_input");
    expect(String(badError?.message)).toContain("Unknown schema");
    const afterBad = cliOk(["entity-list", ...projectDir, "--path", scene]);
    expect(afterBad.count).toBe(beforeBad.count);
    const ghost = runCli([
      "entity-get",
      ...projectDir,
      "--path",
      scene,
      "--id",
      "ghost",
    ]);
    expect(ghost.status).not.toBe(0);
    expect((ghost.json?.error as Record<string, unknown>)?.code).toBe(
      "not_found",
    );
  });

  test("empty-copy parity: GUI, real WebMCP and native CLI agree; reopen repeats; single undo and declarative cost", async ({
    page,
  }, testInfo) => {
    test.setTimeout(900_000);
    const chromePath = resolveChromiumOrSkip(testInfo);
    if (!chromePath) return;

    const browser = await chromium.launch({
      executablePath: chromePath,
      headless: true,
      args: WEBMCP_FLAGS,
    });
    try {
      // ── Channel A: GUI from an empty OPFS copy ────────────────────
      const guiPage = page;
      const guiErrors: string[] = [];
      guiPage.on("pageerror", (error) => guiErrors.push(String(error)));
      await bootEditorPage(guiPage);
      await expect
        .poll(async () => (await sceneEntities(guiPage)).length, {
          timeout: 30_000,
        })
        .toBe(0);

      const guiLogBefore = await logState(guiPage);
      const addBtn = guiPage
        .locator(
          '[data-testid="add-entity-btn"], [data-testid="add-entity-btn-empty"]',
        )
        .first();
      await expect(addBtn).toBeVisible({ timeout: 15_000 });
      await addBtn.click();
      await expect
        .poll(async () => (await sceneEntities(guiPage)).length, {
          timeout: 15_000,
        })
        .toBe(1);
      // GUI creation is one history entry.
      const guiLogAfter = await logState(guiPage);
      expect(guiLogAfter.size).toBe(guiLogBefore.size + 1);
      expect(guiLogAfter.cursor).toBe(guiLogBefore.cursor + 1);

      const guiEntity = (await sceneEntities(guiPage))[0];
      const guiComponents = normalizedComponents(guiEntity);
      expect(guiComponents.map((c) => c.type_id)).toEqual([
        "editor.Sprite2D",
        "editor.Transform2D",
      ]);
      const guiTransform = findComponent(guiComponents, "editor.Transform2D");
      expect(guiTransform?.values?.translation).toEqual({ x: 0, y: 0 });
      const guiSprite = findComponent(guiComponents, "editor.Sprite2D");
      expect(guiSprite?.values?.asset).toBe("");
      expect(guiSprite?.values?.color).toEqual({ r: 1, g: 1, b: 1, a: 1 });
      expect(guiSprite?.values?.anchor).toBe("Center");

      // GUI reopen: save, reload, Load Project, re-observe.
      await saveSceneViaUi(guiPage, "Parity810");
      await guiPage.reload();
      await expect(guiPage.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(guiPage, WASM_LOAD_TIMEOUT);
      await loadProjectViaUi(guiPage);
      await expect
        .poll(async () => (await sceneEntities(guiPage)).length, {
          timeout: 30_000,
        })
        .toBe(1);
      expect(
        normalizedComponents((await sceneEntities(guiPage))[0]),
        "GUI reopen preserves the exact components and values",
      ).toEqual(guiComponents);
      expect(guiErrors, "no page errors in the GUI lane").toEqual([]);

      // ── Channel B: real WebMCP CDP from a second empty copy ───────
      const webCtx = await browser.newContext();
      const webPage = await webCtx.newPage();
      const webErrors: string[] = [];
      webPage.on("pageerror", (error) => webErrors.push(String(error)));
      const client = (await webCtx.newCDPSession(
        webPage,
      )) as unknown as WebMcpClient;
      const discovered = new Map<string, CdpToolInfo>();
      const state = { frameId: "" };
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
          if (tool.frameId) state.frameId = tool.frameId;
        }
      });
      await client.send("WebMCP.enable" as never, {} as never);
      await bootEditorPage(webPage);
      await expect
        .poll(async () => (await sceneEntities(webPage)).length, {
          timeout: 30_000,
        })
        .toBe(0);
      await expect
        .poll(
          () =>
            discovered.has("entity.create") &&
            discovered.has("entity.templates") &&
            state.frameId !== "",
          { timeout: 30_000 },
        )
        .toBe(true);

      // AC1: discovery comes from Rust (composition + materialized values).
      const templates = await invokeToolOk(
        client,
        state.frameId,
        "entity.templates",
        {},
      );
      expect(templates.total).toBe(2);
      const webVisible = (templates.templates as TemplateLike[]).find(
        (t) => t.id === "visible",
      ) as TemplateLike;
      expect(webVisible.components?.map((c) => c.type_id)).toEqual([
        "editor.Transform2D",
        "editor.Sprite2D",
      ]);
      expect(normalizedComponents(webVisible)).toEqual(guiComponents);

      // AC2 + AC3: one declarative call, one history entry, one undo.
      const webLogBefore = await logState(webPage);
      const created = await invokeToolOk(
        client,
        state.frameId,
        "entity.create",
        { name: "Starter810", template: "visible" },
      );
      const starterId = created.entity_id as string;
      const webLogAfter = await logState(webPage);
      expect(
        webLogAfter.size,
        "template entity creation is one history entry",
      ).toBe(webLogBefore.size + 1);
      expect(webLogAfter.cursor).toBe(webLogBefore.cursor + 1);
      const got = await invokeToolOk(client, state.frameId, "entity.get", {
        entity_id: starterId,
      });
      const webComponents = normalizedComponents(got.entity as EntityLike);
      expect(webComponents, "GUI ↔ WebMCP parity").toEqual(guiComponents);

      const undone = await invokeToolOk(
        client,
        state.frameId,
        "scene.undo",
        {},
      );
      expect(undone.ok).toBe(true);
      await expect
        .poll(
          async () =>
            (await sceneEntities(webPage)).some((e) => e.id === starterId),
          { timeout: 15_000 },
        )
        .toBe(false);
      expect((await logState(webPage)).cursor).toBe(webLogBefore.cursor);

      // AC3: historical minimal invocation keeps empty components.
      const bare = await invokeToolOk(client, state.frameId, "entity.create", {
        name: "Bare810",
      });
      const bareId = bare.entity_id as string;
      const bareGot = await invokeToolOk(client, state.frameId, "entity.get", {
        entity_id: bareId,
      });
      expect((bareGot.entity as EntityLike).components ?? []).toEqual([]);
      await invokeToolOk(client, state.frameId, "scene.undo", {});

      // AC3: invalid component → Completed ok:false; the harness helper
      // fails on it, and nothing is written (no partial entity/history).
      const beforeBad = await sceneEntities(webPage);
      const beforeBadLog = await logState(webPage);
      const rawBad = await invokeToolRaw(
        client,
        state.frameId,
        "entity.create",
        {
          name: "Bad810",
          components: [{ type_id: "editor.Nope", values: {} }],
        },
      );
      expect(
        rawBad.ok,
        `invalid component payload: ${JSON.stringify(rawBad)}`,
      ).toBe(false);
      expect(() => assertToolOk("entity.create", rawBad)).toThrow(/ok=false/);
      const afterBad = await sceneEntities(webPage);
      expect(afterBad.length).toBe(beforeBad.length);
      expect(afterBad.some((e) => e.name === "Bad810")).toBe(false);
      expect((await logState(webPage)).size).toBe(beforeBadLog.size);

      // Reopen with the template entity present: save via GUI, reload,
      // Load Project, re-observe through the document and WebMCP.
      const persisted = await invokeToolOk(
        client,
        state.frameId,
        "entity.create",
        { name: "Starter810", template: "visible" },
      );
      const persistedId = persisted.entity_id as string;
      await saveSceneViaUi(webPage, "Parity810Web");
      discovered.clear();
      state.frameId = "";
      await webPage.reload();
      await expect(webPage.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(webPage, WASM_LOAD_TIMEOUT);
      await loadProjectViaUi(webPage);
      await expect
        .poll(() => discovered.has("entity.get") && state.frameId !== "", {
          timeout: 30_000,
        })
        .toBe(true);
      await expect
        .poll(async () => (await sceneEntities(webPage)).length, {
          timeout: 30_000,
        })
        .toBe(1);
      const reopenedEntity = (await sceneEntities(webPage)).find(
        (e) => e.id === persistedId,
      );
      expect(
        reopenedEntity,
        "template entity survives GUI save/reload/Load Project",
      ).toBeTruthy();
      expect(normalizedComponents(reopenedEntity as EntityLike)).toEqual(
        guiComponents,
      );
      const reopenedViaWebmcp = await invokeToolOk(
        client,
        state.frameId,
        "entity.get",
        { entity_id: persistedId },
      );
      expect(
        normalizedComponents(reopenedViaWebmcp.entity as EntityLike),
        "WebMCP reopen read matches the GUI starter components",
      ).toEqual(guiComponents);
      expect(webErrors, "no page errors in the WebMCP lane").toEqual([]);
      await webCtx.close();

      // ── Channel C: native adapter CLI from a third empty copy ─────
      expect(
        cliVisibleComponentsFromEmptyCopy(),
        "native CLI template create matches GUI and WebMCP",
      ).toEqual(guiComponents);
    } finally {
      await browser.close();
    }
  });
});
