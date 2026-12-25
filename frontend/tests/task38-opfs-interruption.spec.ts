/**
 * task38-opfs-interruption.spec.ts — TASK-38 interruption/reload proof.
 *
 * Real write protocol (characterised in crates/editor-storage-web):
 * - Production saves go `js_save_file`/`js_save_binary` (editor-bevy)
 *   with atomic=false: mirror write + flush -> ONE OPFS
 *   createWritable/write/close via `window.opfs_save_file` /
 *   `window.opfs_save_binary`. The close() is the per-file commit point.
 * - `save_scene` order (declared, TASK-4 cross-resource contract):
 *   scene body `scenes/<name>.scene.json` FIRST, then `project.json`.
 *   A body orphan without a metadata reference is therefore the
 *   recoverable outcome of a metadata interruption — never corruption,
 *   because metadata must never reference an uncommitted body.
 * - The atomic=true shadow dance (shadow -> commit -> cleanup, Rust
 *   `wasm_bridge::write_atomic_op`) has no production caller today; it
 *   is pinned by fault-injection unit tests in editor-storage-web
 *   (task38_atomic_*), which cannot be reached from the UI. This spec
 *   covers the interruption points that ARE reachable in a real
 *   browser, at the exact seam Rust calls: the `window.opfs_*`
 *   bridge functions installed by engine-bridge.ts. Wrapping them
 *   from the test is the honest browser fault hook (OPFS has no
 *   route/abort surface); the "hang + reload" case kills the page
 *   mid-save for real.
 *
 * @full — same cohort as crash-recovery.spec.ts (real OPFS in Chromium).
 */

import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const INJECTED = "task38-injected-failure";

async function gotoReady(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
  await waitForEditorReady(page, 60_000);
}

async function reloadReady(page: Page): Promise<void> {
  await page.reload();
  await waitForEditorReady(page, 60_000);
}

/** Load + register a one-entity scene (pattern from cross-resource spec). */
async function setupScene(
  page: Page,
  name: string,
  marker: string,
): Promise<void> {
  await page.evaluate(
    ([n, m]) => {
      const w = window as any;
      (w as any).__editorTest__.load_scene_json(
        JSON.stringify({
          version: "1",
          scene_id: n,
          name: n,
          entities: [
            {
              id: "e1",
              name: m,
              components: [{ type_id: "editor.Name", values: { name: m } }],
            },
          ],
        }),
      );
      (w as any).__editorTest__.scene_create(n);
    },
    [name, marker],
  );
}

async function renameActive(page: Page, newName: string): Promise<void> {
  await page.evaluate((m) => {
    const w = window as any;
    const res = JSON.parse(
      (w as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: {
            type: "RenameEntity",
            entity_id: "e1",
            new_name: m,
          },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      ),
    );
    if (res.error) throw new Error(`rename failed: ${res.error}`);
  }, newName);
}

/** Raw OPFS read (bypasses the Rust mirror): {ok,value} -> value|null. */
async function readOpfs(page: Page, path: string): Promise<string | null> {
  return page.evaluate(async (p) => {
    const r = await (window as any).opfs_load_file(p);
    return r?.ok ? (r.value as string) : null;
  }, path);
}

async function projectScenes(page: Page): Promise<string[]> {
  const raw = await readOpfs(page, "project.json");
  if (!raw) return [];
  return (JSON.parse(raw).scenes ?? []) as string[];
}

/**
 * Wrap `window.opfs_save_file` (the Rust-facing seam) to fail, or hang,
 * writes to exactly `targetPath`. Returns nothing; call restoreFault.
 */
async function installFault(
  page: Page,
  targetPath: string,
  mode: "fail" | "hang",
): Promise<void> {
  await page.evaluate(
    ([target, m]) => {
      const w = window as any;
      w.__task38_orig_opfs_save_file = w.opfs_save_file;
      w.opfs_save_file = (path: string, contents: string) => {
        if (path === target) {
          if (m === "hang") return new Promise(() => {});
          return Promise.resolve({
            ok: false,
            error: `task38-injected-failure:${path}`,
          });
        }
        return w.__task38_orig_opfs_save_file(path, contents);
      };
    },
    [targetPath, mode],
  );
}

async function restoreFault(page: Page): Promise<void> {
  await page.evaluate(() => {
    const w = window as any;
    if (w.__task38_orig_opfs_save_file) {
      w.opfs_save_file = w.__task38_orig_opfs_save_file;
      delete w.__task38_orig_opfs_save_file;
    }
  });
}

/** Attempt a real save_scene; capture rejection instead of throwing. */
async function trySaveScene(
  page: Page,
  name: string,
): Promise<{ ok: boolean; error: string }> {
  return page.evaluate(async (n) => {
    const w = window as any;
    try {
      await (w as any).__editorTest__.save_scene(n);
      return { ok: true, error: "" };
    } catch (e) {
      return { ok: false, error: String(e) };
    }
  }, name);
}

function bodyPath(name: string): string {
  return `scenes/${name}.scene.json`;
}

test.describe(
  "TASK-38 OPFS interruption and reload recovery",
  { tag: ["@full"] },
  () => {
    test("body write failure: save rejects, last confirmed survives reload, retry recovers", async ({
      page,
    }) => {
      await gotoReady(page);
      const name = `task38-body-${Date.now()}`;
      await setupScene(page, name, "ConfirmedV1");

      // Seed confirmed state v1 (body + project.json reference).
      const seed = await trySaveScene(page, name);
      expect(seed.ok, seed.error).toBe(true);
      expect(await projectScenes(page)).toContain(name);

      // Unconfirmed v2 edit; interrupt its body (commit-point) write.
      await renameActive(page, "UnconfirmedV2");
      await installFault(page, bodyPath(name), "fail");
      const failed = await trySaveScene(page, name);
      expect(failed.ok).toBe(false);
      expect(failed.error).toContain(INJECTED);
      await restoreFault(page);

      // Durable body is still v1 (failed close never committed), and an
      // unfaulted retry in the same session recovers to v2.
      expect(await readOpfs(page, bodyPath(name))).toContain("ConfirmedV1");
      const retry = await trySaveScene(page, name);
      expect(retry.ok, retry.error).toBe(true);
      expect(await readOpfs(page, bodyPath(name))).toContain("UnconfirmedV2");

      // Interrupt v3 the same way, then reload: project must open with
      // the last confirmed state (v2), metadata consistent with body.
      await renameActive(page, "UnconfirmedV3");
      await installFault(page, bodyPath(name), "fail");
      const failedV3 = await trySaveScene(page, name);
      expect(failedV3.ok).toBe(false);
      await restoreFault(page);

      await reloadReady(page);
      await page.evaluate(async () => {
        await (window as any).__editorTest__.load_project();
      });
      const body = await readOpfs(page, bodyPath(name));
      expect(body).toContain("UnconfirmedV2");
      expect(body).not.toContain("UnconfirmedV3");
      expect(await projectScenes(page)).toContain(name);
    });

    test("metadata write failure after body: no hybrid reference after reload", async ({
      page,
    }) => {
      await gotoReady(page);
      // Seed a confirmed project first: without any prior successful
      // save there is no project.json to reopen after the interruption.
      const seedName = `task38-seed-${Date.now()}`;
      await setupScene(page, seedName, "SeedMarker");
      const seed = await trySaveScene(page, seedName);
      expect(seed.ok, seed.error).toBe(true);

      const name = `task38-meta-${Date.now()}`;
      await setupScene(page, name, "BodyOnlyMarker");

      // Interrupt the project.json commit only. Body-first order means
      // the body lands; metadata must not reference the new scene.
      await installFault(page, "project.json", "fail");
      const failed = await trySaveScene(page, name);
      expect(failed.ok).toBe(false);
      expect(failed.error).toContain(INJECTED);
      await restoreFault(page);

      // Pre-reload durable state: body persisted, metadata unreferenced.
      expect(await readOpfs(page, bodyPath(name))).toContain("BodyOnlyMarker");
      expect(await projectScenes(page)).not.toContain(name);

      // Reload: project opens (no corruption), still no hybrid reference.
      await reloadReady(page);
      await page.evaluate(async () => {
        await (window as any).__editorTest__.load_project();
      });
      expect(await projectScenes(page)).not.toContain(name);
      expect(await projectScenes(page)).toContain(seedName);
    });

    test("hard kill mid-save (metadata write hangs, page reloads): opens last confirmed", async ({
      page,
    }) => {
      await gotoReady(page);
      const seedName = `task38-killseed-${Date.now()}`;
      await setupScene(page, seedName, "KillSeedMarker");
      const seed = await trySaveScene(page, seedName);
      expect(seed.ok, seed.error).toBe(true);

      const name = `task38-kill-${Date.now()}`;
      await setupScene(page, name, "KilledMidSave");

      // Hang the metadata commit forever, start the real save, and wait
      // until the body commit is durable — the exact crash window
      // between step "body" and step "metadata".
      await installFault(page, "project.json", "hang");
      await page.evaluate((n) => {
        const w = window as any;
        w.__task38_save_error = "";
        (w as any).__editorTest__.save_scene(n).catch((e: unknown) => {
          w.__task38_save_error = String(e);
        });
      }, name);
      await page.waitForFunction(
        async ([p, marker]) => {
          const r = await (window as any).opfs_load_file(p);
          return r?.ok && String(r.value).includes(marker);
        },
        [bodyPath(name), "KilledMidSave"] as const,
        { timeout: 15_000 },
      );
      // Metadata commit never landed before the kill.
      expect(await projectScenes(page)).not.toContain(name);

      await reloadReady(page);
      await page.evaluate(async () => {
        await (window as any).__editorTest__.load_project();
      });
      expect(await projectScenes(page)).not.toContain(name);
      expect(await projectScenes(page)).toContain(seedName);
      // Orphaned body may exist on disk but is unreferenced (declared
      // body-first semantics), and the project still opens cleanly.
      expect(await readOpfs(page, bodyPath(name))).toContain("KilledMidSave");
    });

    test("AC3: failed save through the UI shows an error toast and no success claim", async ({
      page,
    }) => {
      await gotoReady(page);
      const name = `task38-toast-${Date.now()}`;
      await setupScene(page, name, "ToastConfirmed");
      const seed = await trySaveScene(page, name);
      expect(seed.ok, seed.error).toBe(true);

      await renameActive(page, "ToastUnconfirmed");
      await installFault(page, bodyPath(name), "fail");

      // Drive the real save modal (MenuBar save -> SaveSceneModal ->
      // handleSaveConfirm), the same handler the toolbar uses.
      const saveBtn = page.locator('[data-testid="save-btn"]');
      await expect(saveBtn).toBeVisible();
      // The legacy toolbar sits outside the viewport; dispatch the click
      // directly (same pattern as ux-toasts.spec.ts load-btn).
      await saveBtn.dispatchEvent("click");
      const modal = page.locator('[data-testid="save-scene-modal"]');
      await expect(modal).toBeVisible();
      await page.locator('[data-testid="save-scene-name-input"]').fill(name);
      await page.locator('[data-testid="save-scene-confirm-btn"]').click();

      // Actionable error reaches the user; success is NOT claimed.
      const toast = page.locator('[data-testid="toast-error"]');
      await expect(toast).toBeVisible({ timeout: 10_000 });
      await expect(toast).toContainText("Save failed");
      await expect(toast).toContainText(INJECTED);
      await expect(page.locator('[data-testid="toast-success"]')).toHaveCount(
        0,
      );
      await restoreFault(page);

      // And the durable state is still the last confirmed one.
      await reloadReady(page);
      const body = await readOpfs(page, bodyPath(name));
      expect(body).toContain("ToastConfirmed");
      expect(body).not.toContain("ToastUnconfirmed");
    });
  },
);
