/**
 * task50-import-reimport.spec.ts — ImportDialog wired to the real
 * import/reimport backend (TASK-49 contract), on a real browser.
 *
 * - Import via the dialog queues verifiable ops and shows the PENDING
 *   state ("Queued for review — not applied yet") with a link to the
 *   Change Workbench — never a success/applied claim.
 * - Approval in the Change Workbench is the apply point by contract.
 *   TASK-142 fixed the op-shape mismatch (importer ops are
 *   `AssetCommand`s carrying a whole new document; approval now
 *   materializes it): "Approve all" applies the set, the pending card
 *   clears, and the asset appears in the catalog. The "Review in
 *   Change Workbench" route also lands in scene mode with the dock
 *   open (D137-G) — this spec no longer switches mode by hand. The
 *   import provenance sidecar resolves in-session (reimport of the
 *   same bytes is then a no-op).
 * - Reimport of a modified source (picked again in the dialog) queues
 *   again instead of applying.
 * - A reimport that conflicts with editor-owned content warns in the
 *   dialog and preserves the prior edited sidecar until approval.
 * - Reimporting unchanged bytes shows the no-op state.
 */

import { test, expect, type Page } from "@playwright/test";
import { readFileSync } from "node:fs";
import path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const TIMEOUT = 30_000;
const FIXTURE = readFileSync(
  path.join(process.cwd(), "..", "tests", "fixtures", "ldtk", "sample.ldtk"),
);
const MODIFIED = Buffer.concat([FIXTURE, Buffer.from("\n")]);

async function enterAssetAuthoringMode(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await page.evaluate(() => {
    type Mode =
      "scene" | "asset-authoring" | "logic" | "code" | "play" | "world";
    const bridge = (
      window as unknown as { __setEditorMode?: (m: Mode) => void }
    ).__setEditorMode;
    if (typeof bridge !== "function")
      throw new Error("__setEditorMode missing");
    bridge("asset-authoring");
  });
  await page
    .locator('[data-testid="project-asset-browser"]')
    .first()
    .waitFor({ state: "attached", timeout: TIMEOUT });
}

/** Open <ImportDialog /> through the asset browser's file-pick trigger. */
async function openImportDialog(
  page: Page,
): Promise<ReturnType<Page["locator"]>> {
  await page.locator('[data-testid="import-asset-btn"]').first().click();
  await page.evaluate(() => {
    const input = document.querySelector(
      '[data-testid="asset-file-input"]',
    ) as HTMLInputElement | null;
    if (!input) throw new Error("asset-file-input not found");
    const file = new File(["trigger"], "world_1.ldtk", {
      type: "application/octet-stream",
    });
    const dt = new DataTransfer();
    dt.items.add(file);
    Object.defineProperty(input, "files", {
      value: dt.files,
      writable: false,
      configurable: true,
    });
    input.dispatchEvent(new Event("change", { bubbles: true }));
  });
  const dialog = page.locator('[data-testid="import-dialog"]').first();
  await dialog.waitFor({ state: "visible", timeout: TIMEOUT });
  await page
    .locator("#import-kind")
    .waitFor({ state: "visible", timeout: TIMEOUT });
  return dialog;
}

async function pickDialogFile(page: Page, name: string, buffer: Buffer) {
  await page.locator("#import-file").setInputFiles({
    name,
    mimeType: "application/octet-stream",
    buffer,
  });
}

/**
 * Approve the first pending ChangeSet in the Workbench after the
 * dialog's "Review in Change Workbench" click.
 *
 * TASK-142 (D137-G/H): the Review route itself must land in scene mode
 * with the bottom dock open on the Workbench tab showing the pending
 * set (this helper no longer switches mode by hand), and "Approve all"
 * must apply the importer set — the card clears with no
 * `entity_id` op-shape error.
 */
async function approveFirstPendingInWorkbench(page: Page): Promise<string> {
  const panel = page.locator('[data-testid="change-workbench"]');
  await expect(panel).toBeVisible({ timeout: TIMEOUT });
  const firstCard = panel.locator("[data-change-set-id]").first();
  await expect(firstCard).toBeVisible({ timeout: TIMEOUT });
  const approvedId = await firstCard.getAttribute("data-change-set-id");
  if (!approvedId) throw new Error("pending card has no data-change-set-id");
  const expand = firstCard.locator('button[aria-label="Expand"]').first();
  if ((await expand.count()) > 0) await expand.click();
  await firstCard.getByRole("button", { name: "Approve all" }).click();
  await expect(
    panel.locator(`[data-change-set-id="${approvedId}"]`),
  ).toHaveCount(0, { timeout: TIMEOUT });
  await expect(panel.getByText(/missing field `entity_id`/)).toHaveCount(0);
  return approvedId;
}

test.describe(
  "TASK-50 ImportDialog pending vs applied",
  { tag: ["@full"] },
  () => {
    test("import shows queued (not success); Review lands on visible Workbench; Approve all applies and asset is catalogued; sidecar provenance resolves", async ({
      page,
    }) => {
      await enterAssetAuthoringMode(page);
      const dialog = await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, "task50_world.ldtk", FIXTURE);
      const destination = "levels/task50/world.json";
      await page.locator("#import-destination").fill(destination);
      await page.locator('[data-testid="import-submit-btn"]').click();

      // Pending, honestly labelled — and no applied/success claim.
      const queued = page.locator('[data-testid="import-queued"]');
      await expect(queued).toBeVisible({ timeout: TIMEOUT });
      await expect(queued).toContainText("not applied yet");
      await expect(dialog).not.toContainText("Imported successfully");

      // The queued link routes to the Change Workbench (scene mode +
      // dock open, D137-G); approval applies the set (D137-H).
      await page.locator('[data-testid="import-review-workbench-btn"]').click();
      await approveFirstPendingInWorkbench(page);
      await expect(
        page.locator('[data-testid="change-workbench"]'),
      ).toContainText("No pending proposals", { timeout: TIMEOUT });

      // The imported asset is now in the catalog (what the asset
      // browser lists, refreshed by polling).
      const catalogued = await page.evaluate(async () => {
        const w = window as unknown as Record<
          string,
          (...a: never[]) => Promise<string>
        >;
        const raw = await (w as any).__editorTest__.list_scene_assets(null as never);
        const entries = JSON.parse(raw) as Array<{
          logical_path: string;
          role: string;
        }>;
        return entries;
      });
      expect(
        catalogued.some((e) => e.logical_path.startsWith("levels/")),
      ).toBe(true);

      // Provenance: the import wrote its sidecar before queueing, so
      // the destination resolves to a record for this source and
      // reimporting the same staged bytes is a no-op (bridge-level,
      // same staging the dialog performs).
      // NOTE: reload persistence is currently blocked by a backend
      // residual — save_sidecar only queues a mirror write and nothing
      // in the import/approve-failure path flushes it to OPFS, so a
      // reload loses the sidecar ("no sidecar found for source").
      const probe = await page.evaluate(async (ref) => {
        const w = window as unknown as Record<
          string,
          (...a: never[]) => Promise<string>
        >;
        const sidecarRaw = await (w as any).__editorTest__.get_external_source_wasm(ref as never);
        const sidecar = JSON.parse(sidecarRaw) as { source_uri: string };
        const reRaw = await (w as any).__editorTest__.reimport_external_source_wasm(
          "task50_world.ldtk" as never,
        );
        return {
          sourceUri: sidecar.source_uri,
          status: (JSON.parse(reRaw) as { status: string }).status,
        };
      }, destination);
      expect(probe.sourceUri).toBe("task50_world.ldtk");
      expect(probe.status).toBe("no-op");
    });

    test("reimport of a modified source queues (does not apply); approval applies the first pending set", async ({
      page,
    }) => {
      await enterAssetAuthoringMode(page);

      // Import v1 through the dialog (queues; sidecar written), close.
      await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, "task50_reimp.ldtk", FIXTURE);
      await page
        .locator("#import-destination")
        .fill("levels/task50/reimp.json");
      await page.locator('[data-testid="import-submit-btn"]').click();
      await expect(page.locator('[data-testid="import-queued"]')).toBeVisible({
        timeout: TIMEOUT,
      });
      await page
        .locator('[data-testid="import-queued"] button:has-text("Close")')
        .click();
      await expect(page.locator('[data-testid="import-dialog"]')).toBeHidden();

      // Pick the modified source again and reimport: queued, not applied.
      const dialog = await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, "task50_reimp.ldtk", MODIFIED);
      await page.locator('[data-testid="import-reimport-btn"]').click();
      const queued = page.locator('[data-testid="import-queued"]');
      await expect(queued).toBeVisible({ timeout: TIMEOUT });
      await expect(queued).toContainText("not applied yet");
      await expect(dialog).not.toContainText("Imported successfully");

      // Approval applies the first pending set (v1 import and reimport
      // sets are both pending here; the helper asserts the approved
      // card clears with no op-shape error).
      await page.locator('[data-testid="import-review-workbench-btn"]').click();
      await approveFirstPendingInWorkbench(page);
    });

    test("reimport of unchanged bytes shows the no-op state", async ({
      page,
    }) => {
      await enterAssetAuthoringMode(page);
      await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, "task50_noop.ldtk", FIXTURE);
      await page.locator("#import-destination").fill("levels/task50/noop.json");
      await page.locator('[data-testid="import-submit-btn"]').click();
      await expect(page.locator('[data-testid="import-queued"]')).toBeVisible({
        timeout: TIMEOUT,
      });
      // The import sidecar is already persisted (written before
      // queueing), so reimporting the same bytes is a no-op without
      // needing approval first.
      await page
        .locator('[data-testid="import-queued"] button:has-text("Close")')
        .click();
      await expect(page.locator('[data-testid="import-dialog"]')).toBeHidden();

      await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, "task50_noop.ldtk", FIXTURE);
      await page.locator('[data-testid="import-reimport-btn"]').click();
      await expect(page.locator('[data-testid="import-noop"]')).toBeVisible({
        timeout: TIMEOUT,
      });
    });

    test("conflicting reimport warns and preserves the prior editor-owned sidecar", async ({
      page,
    }) => {
      await enterAssetAuthoringMode(page);
      const b64 = FIXTURE.toString("base64");
      const target = "levels/task50/conflict.json";
      const sourceUri = "task50_conflict.ldtk";

      // Arrange at bridge level (task39 pattern): import v1, claim
      // editor ownership in the sidecar, stage changed source bytes.
      const editedSidecar = await page.evaluate(async (bytesB64) => {
        const w = window as unknown as Record<
          string,
          (...a: never[]) => Promise<string>
        >;
        const save = w.opfs_save_file as unknown as (
          p: string,
          c: string,
        ) => Promise<unknown>;
        const rehydrate = (
          w.__editorTest__ as unknown as {
            rehydrateProjectStore: () => Promise<unknown>;
          }
        ).rehydrateProjectStore;
        await (w as any).__editorTest__.import_external_source_wasm(
          "Ldtk" as never,
          "task50_conflict.ldtk" as never,
          bytesB64 as never,
          "levels/task50/conflict.json" as never,
        );
        await rehydrate();
        const raw = await (w as any).__editorTest__.get_external_source_wasm(
          "levels/task50/conflict.json" as never,
        );
        const sidecar = JSON.parse(raw) as {
          mappings: Array<Record<string, unknown>>;
        };
        for (const m of sidecar.mappings) m.ownership = "editor_owned";
        const edited = JSON.stringify(sidecar);
        await save("levels/task50/conflict.json.meta.json", edited);
        await save("task50_conflict.ldtk", `${atob(bytesB64)}\n`);
        await rehydrate();
        return edited;
      }, b64);

      // Act through the dialog: pick the modified file, reimport.
      await openImportDialog(page);
      await page.locator("#import-kind").selectOption("Ldtk");
      await pickDialogFile(page, sourceUri, MODIFIED);
      await page.locator('[data-testid="import-reimport-btn"]').click();

      const queued = page.locator('[data-testid="import-queued"]');
      await expect(queued).toBeVisible({ timeout: TIMEOUT });
      await expect(page.locator('[data-testid="import-conflict"]')).toBeVisible(
        {
          timeout: TIMEOUT,
        },
      );

      // Prior editing preserved: stored sidecar is still the edited one.
      const sidecarAfter = await page.evaluate(async (ref) => {
        const w = window as unknown as Record<
          string,
          (...a: never[]) => Promise<string>
        >;
        return (w as any).__editorTest__.get_external_source_wasm(ref as never);
      }, target);
      expect(sidecarAfter).toBe(editedSidecar);
    });
  },
);
