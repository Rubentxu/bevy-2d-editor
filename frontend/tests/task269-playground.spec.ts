/**
 * task269-playground — TASK-269 real-browser smoke.
 *
 * Test 1 (GUI): from the booted empty editor, the Playground
 * panel (BottomDock tab) runs the composed flow over the
 * shared Rust core — starter discover+snapshot, typed
 * `not_run` at the experiment step (generation spawns a
 * watchdog thread in `run_native`, unavailable on wasm32;
 * the generation core is proven host-side by
 * tests/playground_graphic.rs), then a proposal staged
 * through the GUI pending book previewed/applied through
 * playground steps (bridge GUI→graphic import; the created
 * entity appears in the open document), and annotate.
 * Assertions read the live document snapshot, not just the
 * report.
 *
 * Test 2 (WebMCP): real Chromium 151 with the CDP WebMCP
 * agent surface (TASK-196 harness pattern) discovers
 * `playground.run` / `playground.snapshot` and invokes them
 * over the graphic session — same bridge, same contract as
 * the panel. Since TASK-369 the playtest step runs on the
 * wasm lane (shared replay core degated; verify against
 * the reference Lab world), so the snapshot no longer
 * declares a graphic-playtest NOT_RUN lane — the wasm lane
 * it still declares is graphic-experiment.
 *
 * Config: playwright.task269.config.ts (port 53169).
 * Run: npx playwright test --config=playwright.task269.config.ts --workers=1
 */

import { expect, test, chromium, type Page } from "@playwright/test";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;
const INVOKE_TIMEOUT = 60_000;
const CHROME_151 = path.join(
  os.homedir(),
  ".cache/ms-playwright/chromium-1234/chrome-linux64/chrome",
);
const WEBMCP_FLAGS = [
  "--enable-features=WebMCP,DevToolsWebMCPSupport",
  "--enable-webmcp-testing",
];
const SAMPLE_ID = "gui:task269-sample";

function log269(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK269[${name}] ` + JSON.stringify(data));
}

/** Installed-generator record bytes, shaped exactly as
 * `install_generator_from_dir` writes them (manifest +
 * deny-all grants + local-authorized trust label). */
function generatorRecordJson(): string {
  const manifestPath = path.join(
    process.cwd(),
    "../kits/generators/platformer-native/generator.json",
  );
  const manifest = JSON.parse(fs.readFileSync(manifestPath, "utf8")) as unknown;
  return JSON.stringify({
    manifest,
    grants: { network: false, write_assets: false },
    trust: "local-authorized",
  });
}

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: 60_000,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.playground_run_graphic === "function" &&
      typeof (window as any).__editorTest__.playground_snapshot_graphic === "function" &&
      typeof (window as any).opfs_save_file === "function" &&
      typeof (window as any).__editorTest__.rehydrate_project_store === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

/** Seed the platformer generator record into OPFS and sync
 * the engine mirror — the browser equivalent of the native
 * test's store install. Must run before any playground call
 * (the graphic session hydrates its registry lazily once). */
async function seedGenerator(page: Page): Promise<void> {
  const record = generatorRecordJson();
  await page.evaluate(async (recordJson) => {
    const w = window as any;
    await w.opfs_save_file(
      "generators/gen.platformer.fragment.generator.json",
      recordJson,
    );
    await (w as any).__editorTest__.rehydrate_project_store();
  }, record);
}

async function playgroundSnapshot(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.playground_snapshot_graphic();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function entityCount(page: Page): Promise<number> {
  const snapshot = await playgroundSnapshot(page);
  return snapshot.scene.entity_count as number;
}

/** Stage one guarded CreateEntity proposal through the GUI
 * pending book (submit_pending_change_set), stamped with the
 * open document's current revision so the transactional
 * guard/CAS validates it on import. */
async function stageSampleChange(page: Page): Promise<void> {
  const revision = (await playgroundSnapshot(page)).document_revision as string;
  await page.evaluate(
    ({ revision: rev, sampleId }) => {
      const w = window as any;
      return (w as any).__editorTest__.submit_pending_change_set(
        JSON.stringify({
          id: sampleId,
          origin: "Agent",
          actor: "agent:playground-test",
          rationale: "TASK-269 smoke staged proposal",
          ops: [
            {
              type: "CreateEntity",
              id: "task269-created",
              name: "Created",
              components: [],
            },
          ],
          submitted_at_ms: Date.now(),
          base_revision: rev,
        }),
      );
    },
    { revision, sampleId: SAMPLE_ID },
  );
}

async function firstEntityId(page: Page): Promise<string> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_scene_snapshot();
    const doc = typeof raw === "string" ? JSON.parse(raw) : raw;
    return doc.entities[0].id as string;
  });
}

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task269-scene",
  name: "TASK269 Scene",
  entities: [
    {
      id: "task269-target",
      name: "Target",
      components: [
        { type_id: "editor.Name", values: { name: "Target" } },
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 1, y: 2 } },
        },
      ],
    },
  ],
};

interface CdpToolInfo {
  name: string;
  frameId?: string;
}

type WebMcpClient = Awaited<
  ReturnType<Awaited<ReturnType<typeof chromium.launch>>["newContext"]>["newCDPSession"]
>;

function invokeTool(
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
    const onResponded = (event: {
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

test.describe("Playground GUI + WebMCP (TASK-269)", () => {
  test("full flow from the GUI panel over the shared core", async ({ page }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);
    await seedGenerator(page);

    const before = await entityCount(page);
    log269("before", { entities: before });

    await page.getByTestId("bottom-dock-tab-playground").click();
    await expect(page.getByTestId("playground-panel")).toBeVisible({
      timeout: 30_000,
    });

    // Starter flow: discover + snapshot over the open document.
    await page.getByTestId("pg-starter").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 60_000,
    });
    await expect(page.getByTestId("pg-step-0-discover")).toContainText("ok");
    await expect(page.getByTestId("pg-step-1-snapshot")).toContainText("ok");

    // Experiment generation is NOT_RUN on the wasm lane
    // (native watchdog thread + Instant deadlines in
    // run_native — see snapshot declarations): the step must
    // stop typed `not_run`, never trap or fake success. The
    // generation core itself is proven host-side by
    // tests/playground_graphic.rs on the native lane.
    await page.getByTestId("pg-add-experiment").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-step-2-run_experiment")).toContainText(
      "not_run",
      { timeout: 60_000 },
    );
    await page.getByTestId("pg-clear").click();

    // Stage a guarded proposal through the GUI pending book
    // (the browser publish path while generation is
    // native-only), then preview/apply it through playground
    // steps over the same book (bridge GUI→graphic import).
    await stageSampleChange(page);
    await page.getByTestId("pg-snapshot").click();
    await expect(page.getByTestId(`pg-pending-${SAMPLE_ID}`)).toBeVisible({
      timeout: 60_000,
    });

    await page.getByTestId(`pg-preview-${SAMPLE_ID}`).click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 60_000,
    });
    await expect.poll(() => entityCount(page), { timeout: 30_000 }).toBe(before);

    await page.getByTestId(`pg-apply-${SAMPLE_ID}`).click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 60_000,
    });
    await expect
      .poll(() => entityCount(page), { timeout: 60_000 })
      .toBeGreaterThan(before);
    const afterApply = await playgroundSnapshot(page);
    expect(
      (afterApply.pending_changes as Array<{ id: string }>).some(
        (cs) => cs.id === SAMPLE_ID,
      ),
      "applied proposal leaves the pending book",
    ).toBe(false);
    log269("after-apply", { entities: afterApply.scene.entity_count });

    // Annotate a created entity (fresh flow after clearing).
    const entityId = await firstEntityId(page);
    await page.getByTestId("pg-clear").click();
    await page.getByTestId("pg-entity-id").fill(entityId);
    await page.getByTestId("pg-add-annotate").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 60_000,
    });
    const afterAnnotate = await playgroundSnapshot(page);
    expect(afterAnnotate.annotations.length).toBeGreaterThan(0);
    log269("done", { annotated: entityId });
  });

  // TASK-378: a fresh project installs no generator records, so
  // the picker must say so out loud (never a mute placeholder):
  // the select declares "No generators installed in this
  // project", the empty-state text names the store path and the
  // native install lane, and the pre-filled id still gets its
  // describe — surfacing the typed not-installed reason.
  // Seeding the record + Reload then lists the builtin with its
  // schema (discovery re-hydrates per call).
  test("fresh project: empty generator list is declared, reload after install lists the builtin", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);
    // Deliberately NO seedGenerator here: fresh profile.

    await page.getByTestId("bottom-dock-tab-playground").click();
    await expect(page.getByTestId("playground-panel")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("pg-generators-empty")).toBeVisible({
      timeout: 60_000,
    });
    await expect(page.getByTestId("pg-generators-empty")).toContainText(
      "No generators installed in this project",
    );
    const freshOptions = await page
      .getByTestId("pg-generator-select")
      .locator("option")
      .allTextContents();
    log269("fresh-options", { options: freshOptions });
    expect(freshOptions).toEqual(["No generators installed in this project"]);
    await expect(page.getByTestId("pg-generator-id")).toHaveValue(
      "gen.platformer.fragment",
    );
    await expect(page.getByTestId("pg-generator-describe-error")).toBeVisible(
      { timeout: 60_000 },
    );
    await expect(page.getByTestId("pg-generator-describe-error")).toContainText(
      "isn't installed in this project",
    );
    await expect(page.getByTestId("pg-generator-schema")).toHaveCount(0);

    // Reload in the still-fresh state stays honestly empty.
    await page.getByTestId("pg-generator-reload").click();
    await expect(page.getByTestId("pg-generators-empty")).toBeVisible({
      timeout: 60_000,
    });

    // Install into the store (the TASK-371 probe state), then
    // Reload: the builtin appears with its parameter schema.
    await seedGenerator(page);
    await page.getByTestId("pg-generator-reload").click();
    await expect(page.getByTestId("pg-generator-schema")).toBeVisible({
      timeout: 60_000,
    });
    const seededOptions = await page
      .getByTestId("pg-generator-select")
      .locator("option")
      .allTextContents();
    const schemaText = (
      await page.getByTestId("pg-generator-schema").innerText()
    ).replace(/\s+/g, " ");
    log269("seeded", { options: seededOptions, schema: schemaText });
    expect(seededOptions.some((o) => o.includes("gen.platformer.fragment"))).toBe(
      true,
    );
    for (const param of [
      "platform_count",
      "pickup_count",
      "level_width",
      "enemy_speed",
    ]) {
      expect(schemaText).toContain(param);
    }
    await expect(page.getByTestId("pg-generators-empty")).toHaveCount(0);
  });

  test("WebMCP playground tools on the graphic session", async () => {
    test.setTimeout(600_000);
    expect(
      fs.existsSync(CHROME_151),
      `Chromium 151 binary required at ${CHROME_151} (WebMCP probe TASK-196)`,
    ).toBe(true);

    const browser = await chromium.launch({
      executablePath: CHROME_151,
      headless: true,
      args: WEBMCP_FLAGS,
    });
    try {
      const context = await browser.newContext();
      const page = await context.newPage();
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

      await bootToEditor(page);
      await seedGenerator(page);
      await page.evaluate((scene) => {
        const w = window as unknown as {
          load_scene_json: (json: string) => unknown;
        };
        return (w as any).__editorTest__.load_scene_json(JSON.stringify(scene));
      }, CUSTOM_SCENE);
      await expect(page.locator("text=Target").first()).toBeVisible({
        timeout: 30_000,
      });

      await expect
        .poll(() => discovered.has("playground.run"), { timeout: 30_000 })
        .toBe(true);
      await expect
        .poll(() => discovered.has("playground.snapshot"), { timeout: 30_000 })
        .toBe(true);
      expect(frameId, "toolsAdded carries a frameId").not.toBe("");

      const snapshot = await invokeTool(client, frameId, "playground.snapshot", {});
      expect(snapshot.ok, `snapshot: ${JSON.stringify(snapshot)}`).toBe(true);
      expect(Array.isArray(snapshot.pending_changes)).toBe(true);
      // TASK-369 degated the shared playtest core for wasm32
      // (verify/inspect/diagnose run in-browser against the
      // reference Lab world), so the graphic snapshot no
      // longer declares a graphic-playtest NOT_RUN lane:
      // GRAPHIC_PLAYGROUND_NOT_RUN carries only
      // graphic-discovery-context + assistant-provider, and
      // snapshot_at adds graphic-experiment on wasm32
      // (playground_graphic.rs). DocumentPlayback (user-world
      // playback in editor-bevy) stays native but is not
      // declared in this snapshot's not_run.
      const notRun = snapshot.not_run as string[];
      expect(
        notRun.some((line) => line.includes("graphic-playtest")),
        "snapshot no longer declares a wasm playtest NOT_RUN lane (TASK-369)",
      ).toBe(false);
      expect(
        notRun.some((line) => line.includes("graphic-experiment")),
        "snapshot declares the wasm experiment NOT_RUN lane",
      ).toBe(true);

      const run = await invokeTool(client, frameId, "playground.run", {
        flow: {
          flow_id: "webmcp-task269",
          steps: [
            { step: "discover", query: {} },
            { step: "snapshot" },
          ],
        },
      });
      expect(run.ok, `run: ${JSON.stringify(run)}`).toBe(true);
      expect(run.completed).toBe(true);
      expect((run.steps as unknown[]).length).toBe(2);

      const bad = await invokeTool(client, frameId, "playground.run", {
        flow: { flow_id: "", steps: [] },
      });
      expect(bad.ok).toBe(false);
      expect((bad.error as Record<string, unknown>).code).toBe("invalid_input");

      // Generation is NOT_RUN on the wasm lane (run_native
      // watchdog thread): the report must stop typed at the
      // experiment step with code not_run — never a trap.
      const experiment = await invokeTool(client, frameId, "playground.run", {
        flow: {
          flow_id: "webmcp-task269-exp",
          steps: [
            {
              step: "run_experiment",
              spec: {
                experiment_id: "pg-exp",
                budget: {
                  max_variants: 16,
                  max_steps_per_variant: 8,
                  max_total_output_bytes: 4194304,
                },
                variants: [
                  {
                    variant_id: "v43",
                    steps: [
                      {
                        generator_id: "gen.platformer.fragment",
                        seed: 43,
                        parameters: {},
                      },
                    ],
                  },
                ],
              },
            },
            { step: "snapshot" },
          ],
        },
      });
      expect(experiment.ok, `experiment: ${JSON.stringify(experiment)}`).toBe(true);
      expect(experiment.completed).toBe(false);
      const failure = (experiment.steps as Array<Record<string, any>>)[0]
        ?.failure as Record<string, any>;
      expect(failure?.error?.code).toBe("not_run");

      // Stage via the GUI book, then preview + apply through
      // playground steps (bridge GUI→graphic import).
      await stageSampleChange(page);
      const previewed = await invokeTool(client, frameId, "playground.run", {
        flow: {
          flow_id: "webmcp-task269-preview",
          steps: [{ step: "preview_change", change_id: SAMPLE_ID }],
        },
      });
      expect(previewed.completed, `previewed: ${JSON.stringify(previewed)}`).toBe(true);

      const applied = await invokeTool(client, frameId, "playground.run", {
        flow: {
          flow_id: "webmcp-task269-apply",
          steps: [{ step: "apply_change", change_id: SAMPLE_ID }],
        },
      });
      expect(applied.completed, `applied: ${JSON.stringify(applied)}`).toBe(true);
      const after = await invokeTool(client, frameId, "playground.snapshot", {});
      const count = (after.scene as Record<string, unknown>).entity_count as number;
      expect(count).toBeGreaterThan(1);
      log269("webmcp-done", { entities: count });
    } finally {
      await browser.close();
    }
  });
});
