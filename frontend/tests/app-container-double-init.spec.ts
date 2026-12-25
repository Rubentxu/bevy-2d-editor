import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * AppContainer double-init coherence (TASK-12)
 *
 * `init_project_store` (editor-wasm) publishes a single `AppContainer`
 * { session, opfs_store } in a `OnceLock` and is first-wins idempotent:
 * a second call returns `Ok(())` immediately without re-hydrating,
 * rebuilding the session, or re-registering the editor-model port mirrors.
 *
 * Before TASK-12 the store/session statics were independent `OnceLock`s
 * while the thread_local port mirrors were overwritten on every init, so a
 * second init split the brain: workbench exports kept reading the first
 * session/store while Bevy read the new ones through the ports. This spec
 * drives a DIRECT second/third init through the test bridge
 * (`window.__editorTest__.initProjectStore`, next to
 *  `__editorTest__.rehydrateProjectStore`)
 * and asserts the observable coherence that falsifies the split-brain:
 *
 *  (a) a pending ChangeSet submitted before the re-init is observable;
 *  (b) `__editorTest__.initProjectStore()` resolves Ok on the 2nd and 3rd calls;
 *  (c) the same pending ChangeSet is still visible and operable afterwards
 *      (approving it applies via the original session, snapshot coherent);
 *  (d) a raw OPFS write (`window.opfs_save_file`, bypassing the mirror)
 *      followed by `__editorTest__.rehydrateProjectStore()` is visible through the
 *      engine (`list_scenes` reads `project.json` from the mirror) — with
 *      the old double-owner code, rehydrate refreshed the FIRST store
 *      while the port pointed at the SECOND, so the marker stayed hidden.
 *
 * Helpers are copied from `mid-apply-restore.spec.ts` (module-private
 * there; same precedent as `cross-resource-atomicity.spec.ts`).
 */

const SCENE = {
  version: "1",
  scene_id: "double-init-e2e",
  name: "Double Init E2E",
  entities: [
    {
      id: "e1",
      name: "OriginalName",
      components: [
        { type_id: "editor.Name", values: { name: "OriginalName" } },
      ],
    },
  ],
};

const OP_CREATE = {
  type: "CreateEntity",
  id: "e3",
  name: "CreatedEntity",
  components: [{ type_id: "editor.Name", values: { name: "CreatedEntity" } }],
};

/** Summary (op_count) of a pending ChangeSet, or undefined when absent. */
async function pendingSummaryById(
  page: import("@playwright/test").Page,
  changeId: string,
) {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_pending_change_sets(),
  );
  const pending =
    typeof raw === "string" ? (raw ? JSON.parse(raw) : []) : (raw ?? []);
  return (pending as Array<Record<string, unknown>>).find(
    (cs) => cs["id"] === changeId,
  );
}

/** Sorted entity names in the active scene snapshot. */
async function sceneNames(
  page: import("@playwright/test").Page,
): Promise<string[]> {
  const snap = JSON.parse(
    await page.evaluate(() => (window as any).__editorTest__.get_scene_snapshot()),
  );
  return snap.entities.map((e: { name: string }) => e.name).sort();
}

/** Scene names from `list_scenes()` (robust to string/array/object shapes,
 * same tolerance as `engine-init-recovery.spec.ts`). */
async function sceneList(
  page: import("@playwright/test").Page,
): Promise<string[]> {
  const scenes = await page.evaluate(async () => {
    const raw = await (window as any).__editorTest__.list_scenes();
    return typeof raw === "string" ? (raw ? JSON.parse(raw) : []) : raw;
  });
  const list = Array.isArray(scenes) ? scenes : (scenes?.scenes ?? []);
  return list.map((s: { name?: string; id?: string } | string) =>
    typeof s === "string" ? s : (s.name ?? s.id ?? ""),
  );
}

test.describe("AppContainer double init", { tag: ["@domain"] }, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );
  });

  test("second and third direct init keep pending session and store coherent", async ({
    page,
  }) => {
    // The direct-init test hook must exist on the dev/test namespace.
    const hookType = await page.evaluate(
      () => typeof (window as any).__editorTest__?.initProjectStore,
    );
    expect(hookType).toBe("function");

    // (a) Observable pending ChangeSet created BEFORE the re-init.
    const changeId = `double-init-${Date.now()}`;
    const submitted = await page.evaluate(
      ([id, ops]) =>
        (window as any).__editorTest__.submit_pending_change_set(
          JSON.stringify({
            id,
            origin: "Human",
            actor: "user",
            rationale: "TASK-12 double-init coherence probe",
            ops,
            submitted_at_ms: Date.now(),
          }),
        ),
      [changeId, [OP_CREATE]],
    );
    expect(submitted).toBeTruthy();
    const before = await pendingSummaryById(page, changeId);
    expect(before).toBeTruthy();
    expect(before!["op_count"]).toBe(1);
    expect(await sceneNames(page)).toEqual(["OriginalName"]);

    // (b) Direct second AND third init: both resolve Ok (first-wins).
    for (let attempt = 2; attempt <= 3; attempt++) {
      const result = await page.evaluate(async () => {
        try {
          await (window as any).__editorTest__.initProjectStore();
          return { ok: true, error: "" };
        } catch (e) {
          return { ok: false, error: String(e) };
        }
      });
      expect(result.ok, `init attempt ${attempt}: ${result.error}`).toBe(true);
    }

    // (c) The pre-init pending ChangeSet is still visible under the same id
    // and still operable: approving it applies through the original
    // session and the snapshot reflects exactly that one op.
    const after = await pendingSummaryById(page, changeId);
    expect(after).toBeTruthy();
    expect(after!["id"]).toBe(changeId);
    expect(after!["op_count"]).toBe(1);
    expect(await sceneNames(page)).toEqual(["OriginalName"]);

    const approval = await page.evaluate(
      ([id]) => {
        try {
          return {
            ok: true,
            value: (window as any).__editorTest__.approve_selected_ops(
              id,
              JSON.stringify([0]),
            ),
          };
        } catch (e) {
          return { ok: false, error: String(e) };
        }
      },
      [changeId],
    );
    expect(approval.ok).toBe(true);
    expect(await sceneNames(page)).toEqual(["CreatedEntity", "OriginalName"]);
    expect(await pendingSummaryById(page, changeId)).toBeUndefined();

    // (d) Raw OPFS write bypassing the mirror + rehydrate must be visible
    // through the engine store (the single container store). Baseline:
    // the marker scene is not listed yet.
    const markerScene = `double-init-marker-${Date.now()}`;
    expect(await sceneList(page)).not.toContain(markerScene);

    const written = await page.evaluate(async (marker) => {
      const r = await (window as any).opfs_save_file(
        "project.json",
        JSON.stringify({
          version: "0.1",
          name: "double-init-e2e",
          scenes: [marker],
          schemas: [],
          active_scene: marker,
        }),
      );
      if (!r?.ok) throw new Error(`opfs_save_file failed: ${r?.error}`);
      await (window as any).__editorTest__.rehydrateProjectStore();
      return true;
    }, markerScene);
    expect(written).toBe(true);
    expect(await sceneList(page)).toContain(markerScene);
  });
});
