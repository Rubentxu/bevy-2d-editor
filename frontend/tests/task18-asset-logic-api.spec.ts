import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * TASK-18 — AssetApi + LogicApi against the real WASM bridge.
 *
 * AC3 (real half), complementing `task18-asset-logic-fake.spec.ts`:
 * - Asset: save/reopen roundtrip through the typed backend
 *   (`openSceneAsset` → edit → `saveSceneAsset` → `openSceneAsset`),
 *   plus the typed missing-asset failure on the real Rust string.
 * - Logic: create/open/edit/undo through the typed backend
 *   (`openLogicGraphAsset`/`getActiveLogicGraph`), plus the typed
 *   missing-graph failure.
 *
 * How the TS backend is reached: the spec dynamically imports the
 * Vite-served service modules (`/src/services/scene-assets.ts`,
 * `/src/services/logic-graphs.ts`) inside the page, so assertions run
 * through the NEW delegating façades against the real Rust bindings
 * — not around them. Setup/edit/undo machinery uses the raw window
 * bindings, following the sibling spec patterns
 * (`project-asset-browser.spec.ts`, `perf-logic-graph.spec.ts`,
 * `logic-graph-persistence.spec.ts`); every asserted read goes
 * through the typed TS layer. Existing specs remain the UI-level
 * proof and are run alongside, not duplicated here.
 *
 * Falsation: the missing-id assertions check the typed error NAME,
 * CODE and class identity. If the TS classification were removed,
 * the raw Rust string (`"Asset not found: …"`) would escape instead
 * and `name`/`code`/`instanceof` would not match.
 */
test.describe(
  "TASK-18 AssetApi + LogicApi (real WASM)",
  { tag: ["@domain"] },
  () => {
    test.beforeEach(async ({ page }) => {
      await page.goto("/?skip-welcome=1");
      await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
        timeout: WASM_LOAD_TIMEOUT,
      });
      await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
      await page.waitForFunction(
        () =>
          typeof (window as any).__editorTest__.create_scene_asset === "function" &&
          typeof (window as any).__editorTest__.open_scene_asset === "function" &&
          typeof (window as any).__editorTest__.save_scene_asset === "function" &&
          typeof (window as any).__editorTest__.create_logic_graph_asset === "function" &&
          typeof (window as any).__editorTest__.open_logic_graph_asset === "function" &&
          typeof (window as any).__editorTest__.get_logic_graph === "function",
        { timeout: WASM_LOAD_TIMEOUT },
      );
      // Fire-and-forget like project-asset-browser.spec.ts: on a fresh
      // profile load_project rejects with "project.json not found".
      await page.evaluate(() => {
        (window as any).__editorTest__.load_project()?.catch?.(() => undefined);
      });
      await page.waitForTimeout(500);
    });

    test("asset save/reopen roundtrips an edit through AssetApi", async ({
      page,
    }) => {
      const result = await page.evaluate(async () => {
        const w = window as any;
        const svcPath: string = "/src/services/scene-assets.ts";
        const svc = await import(svcPath);

        const beforeIds = new Set(
          (await svc.listSceneAssets()).map((e: any) => e.asset_id),
        );
        (w as any).__editorTest__.create_scene_asset("Task18Asset", "actor");

        let entry: any = null;
        for (let i = 0; i < 50 && !entry; i++) {
          const list = await svc.listSceneAssets();
          entry = list.find((e: any) => !beforeIds.has(e.asset_id)) ?? null;
          if (!entry) await new Promise((r) => setTimeout(r, 100));
        }
        if (!entry) throw new Error("created asset never entered the catalog");

        const openedJson = await svc.openSceneAsset(entry.asset_id);
        const opened = JSON.parse(openedJson);

        // dispatch_asset_command parses a BARE AssetCommand (no envelope).
        await svc.dispatchAssetCommand(
          JSON.stringify({
            type: "AddEntity",
            local_id: "e1",
            name: "Task18Entity",
            local_path: "/task18",
            components: [],
          }),
        );

        const saved = await svc.saveSceneAsset();
        const reopened = JSON.parse(await svc.openSceneAsset(entry.asset_id));
        const catalogAfter = await svc.listSceneAssets();
        const catalogEntry = catalogAfter.find(
          (e: any) => e.asset_id === entry.asset_id,
        );

        return {
          assetId: entry.asset_id,
          openedAssetId: opened.asset_id,
          saved,
          reopenedNames: (reopened.entities ?? []).map((e: any) => e.name),
          // save bumps the CATALOG version; the body version field stays.
          catalogVersion: catalogEntry?.current_version,
        };
      });

      expect(result.openedAssetId).toBe(result.assetId);
      expect(result.saved).toContain("Saved");
      expect(result.reopenedNames).toContain("Task18Entity");
      expect(result.catalogVersion).toBeGreaterThanOrEqual(2);
    });

    test("asset open of missing id throws typed AssetNotFoundError (real Rust string)", async ({
      page,
    }) => {
      const result = await page.evaluate(async () => {
        const svcPath: string = "/src/services/scene-assets.ts";
        const assetApiPath: string = "/src/services/asset-api.ts";
        const svc = await import(svcPath);
        const api = await import(assetApiPath);
        try {
          await svc.openSceneAsset("task18-definitely-missing-xyz");
          return { threw: false };
        } catch (e: any) {
          return {
            threw: true,
            name: e?.name,
            code: e?.code,
            assetId: e?.assetId,
            isAssetNotFound: e instanceof api.AssetNotFoundError,
            isSyntaxError: e instanceof SyntaxError,
            message: String(e?.message ?? e),
          };
        }
      });

      expect(result.threw).toBe(true);
      expect(result.name).toBe("AssetNotFoundError");
      expect(result.code).toBe("NOT_FOUND");
      expect(result.assetId).toBe("task18-definitely-missing-xyz");
      expect(result.isAssetNotFound).toBe(true);
      expect(result.isSyntaxError).toBe(false);
      expect(result.message).toContain("task18-definitely-missing-xyz");
    });

    test("logic create/open/edit/undo roundtrips through LogicApi", async ({
      page,
    }) => {
      const result = await page.evaluate(async () => {
        const w = window as any;
        const logicSvcPath: string = "/src/services/logic-graphs.ts";
        const svc = await import(logicSvcPath);

        (w as any).__editorTest__.create_logic_graph_asset("task18_graph", "logic/task18");

        let listed = false;
        for (let i = 0; i < 50 && !listed; i++) {
          const entries = await svc.listLogicGraphAssets();
          listed = entries.some((e: any) => e.asset_id === "task18_graph");
          if (!listed) await new Promise((r) => setTimeout(r, 100));
        }
        if (!listed) throw new Error("created graph never entered the catalog");

        const opened = JSON.parse(
          await svc.openLogicGraphAsset("task18_graph"),
        );
        const activeAfterOpen = await svc.getActiveLogicGraph();

        await (w as any).__editorTest__.dispatch_logic_command(
          JSON.stringify({
            type: "AddNode",
            node_id: "task18-node",
            role: "actuator",
            node_type_id: "transform.translate",
            field_values: { x: 1 },
            controller_id: null,
          }),
        );
        const activeAfterEdit = await svc.getActiveLogicGraph();

        await (w as any).__editorTest__.undo_logic();
        const activeAfterUndo = await svc.getActiveLogicGraph();

        return {
          openedAssetId: opened.asset_id,
          activeAfterOpenId: activeAfterOpen?.asset_id,
          nodesAfterEdit: (activeAfterEdit?.nodes ?? []).map(
            (n: any) => n.node_id,
          ),
          nodesAfterUndo: (activeAfterUndo?.nodes ?? []).map(
            (n: any) => n.node_id,
          ),
        };
      });

      expect(result.openedAssetId).toBe("task18_graph");
      expect(result.activeAfterOpenId).toBe("task18_graph");
      expect(result.nodesAfterEdit).toContain("task18-node");
      expect(result.nodesAfterUndo).not.toContain("task18-node");
    });

    test("logic open of missing id throws typed LogicGraphNotFoundError (real Rust string)", async ({
      page,
    }) => {
      const result = await page.evaluate(async () => {
        const logicSvcPath: string = "/src/services/logic-graphs.ts";
        const logicApiPath: string = "/src/services/logic-api.ts";
        const svc = await import(logicSvcPath);
        const api = await import(logicApiPath);
        try {
          await svc.openLogicGraphAsset("task18-definitely-missing-xyz");
          return { threw: false };
        } catch (e: any) {
          return {
            threw: true,
            name: e?.name,
            code: e?.code,
            assetId: e?.assetId,
            isLogicGraphNotFound: e instanceof api.LogicGraphNotFoundError,
            isSyntaxError: e instanceof SyntaxError,
            message: String(e?.message ?? e),
          };
        }
      });

      expect(result.threw).toBe(true);
      expect(result.name).toBe("LogicGraphNotFoundError");
      expect(result.code).toBe("NOT_FOUND");
      expect(result.assetId).toBe("task18-definitely-missing-xyz");
      expect(result.isLogicGraphNotFound).toBe(true);
      expect(result.isSyntaxError).toBe(false);
      expect(result.message).toContain("task18-definitely-missing-xyz");
    });
  },
);
