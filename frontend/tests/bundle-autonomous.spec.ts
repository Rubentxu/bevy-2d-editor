/**
 * TASK-522 (DIST-03) — autonomous web bundle consumer journey.
 *
 * Runs against `scripts/serve-bundle.mjs` serving only the built
 * bundle bytes (see `playwright.task522.config.ts`; point
 * `TASK522_BUNDLE_ROOT` at an extracted tarball copy to exclude the
 * checkout entirely). No Vite dev server, no mocks, no OPFS seeding
 * from Node: every step is the GUI route a bundle user walks —
 *
 *   1. editor boots from the bundle and reports ready;
 *   2. File → "Open Demo-Plataformas Example" mounts the real sample
 *      the bundle ships (5 entities in the Hierarchy);
 *   3. a new entity is created from the Hierarchy button, renamed in
 *      the Inspector, and saved with the toolbar Save button;
 *   4. the persisted scene bytes in OPFS carry the new entity, and
 *      after a full page reload the reopened project still shows it;
 *   5. the gallery tab lists the 4 shipped entries from the bundle
 *      (`/gallery/index.json`), an example-scene entry previews, and
 *      a kit entry declares its C09 limit instead of a dead button;
 *   6. missing sample/gallery files answer a plain 404 (never the
 *      SPA fallback), and no request leaks to a dev server or to
 *      `/src/...` checkout paths.
 *
 * Screenshots land in `/tmp/task522/` as evidence.
 */

import { test, expect, type Page } from "@playwright/test";
import { mkdirSync } from "node:fs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const SHOT_DIR = "/tmp/task522";
const LOAD_TIMEOUT = 60_000;
const DEMO_ENTITY_NAMES = ["Player", "Ground", "Platform", "Coin", "Goal"];
const PROBE_NAME = "BundleProbe522";
const GALLERY_IDS = [
  "gallery.character-creature",
  "gallery.composition-lab",
  "gallery.platformer-fragment",
  "gallery.platformer-kit",
];

async function expectDemoSceneLoaded(page: Page): Promise<void> {
  const panel = page.locator('[data-testid="hierarchy-panel"]');
  await expect(panel).toBeVisible({ timeout: LOAD_TIMEOUT });
  for (const name of DEMO_ENTITY_NAMES) {
    await expect(panel).toContainText(name, { timeout: LOAD_TIMEOUT });
  }
  const rows = page.locator(
    '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
  );
  await expect(rows).toHaveCount(DEMO_ENTITY_NAMES.length, {
    timeout: LOAD_TIMEOUT,
  });
}

async function shot(page: Page, name: string): Promise<void> {
  mkdirSync(SHOT_DIR, { recursive: true });
  await page.screenshot({ path: `${SHOT_DIR}/${name}`, fullPage: true });
}

test.describe("TASK-522 autonomous bundle", () => {
  test.setTimeout(300_000);

  test("consumer journey on bundle bytes only: demo, create/save/reopen entity, gallery", async ({
    page,
    request,
  }) => {
    await page.setViewportSize({ width: 1600, height: 1000 });

    // Leak watch: the bundle must never call the shared dev server
    // or checkout source paths.
    const requestedUrls: string[] = [];
    page.on("request", (req) => requestedUrls.push(req.url()));

    // 1. Editor ready from the bundle alone.
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page, 120_000);
    console.log("[task522] editor ready on bundle bytes");

    // 2. Real sample through the GUI File menu.
    await page.locator('[data-testid="menu-file"] .menu-trigger').click();
    const menuItem = page.locator('[data-testid="open-demo-plataformas-btn"]');
    await expect(menuItem).toBeVisible({ timeout: LOAD_TIMEOUT });
    await menuItem.click();
    await expectDemoSceneLoaded(page);
    await shot(page, "01-demo-loaded.png");
    console.log("[task522] demo-plataformas loaded from bundle (5 entities)");

    // 3. Create an entity from the Hierarchy, rename it in the
    // Inspector (observable field), then save with the toolbar.
    await page.locator('[data-testid="add-entity-btn"]').first().click();
    const panel = page.locator('[data-testid="hierarchy-panel"]');
    await expect(
      panel.locator(
        '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
      ),
    ).toHaveCount(DEMO_ENTITY_NAMES.length + 1, { timeout: LOAD_TIMEOUT });

    // The production bundle exposes no `__editorTest__` bridge
    // (DEV-gated in engine-bridge.ts), so the new row is found in
    // the DOM: the one hierarchy row that is not a demo entity.
    const newRow = panel
      .locator(
        '[data-testid^="hierarchy-entity-"]:not([data-testid^="hierarchy-entity-input-"])',
      )
      .filter({ hasNotText: /Player|Ground|Platform|Coin|Goal/ })
      .first();
    await expect(newRow, "the added entity row is in the hierarchy").toBeVisible({
      timeout: LOAD_TIMEOUT,
    });
    await newRow.click();
    const nameInput = page
      .locator('[data-testid^="entity-name-"]:not([data-testid^="entity-name-error"])')
      .first();
    await expect(nameInput).toBeVisible({ timeout: LOAD_TIMEOUT });
    await nameInput.fill(PROBE_NAME);
    await nameInput.press("Enter");
    await expect(panel).toContainText(PROBE_NAME, { timeout: LOAD_TIMEOUT });
    await shot(page, "02-entity-created-renamed.png");
    console.log(`[task522] created + renamed entity ${PROBE_NAME}`);

    await page.locator('[data-testid="save-btn"]').click();
    const modal = page.locator('[data-testid="save-scene-modal"]');
    if (await modal.isVisible().catch(() => false)) {
      await page.locator('[data-testid="save-scene-confirm-btn"]').click();
    }

    // 4a. Persisted bytes: the OPFS scene document carries the entity.
    await expect
      .poll(
        async () => {
          const res = await page.evaluate(async () => {
            const w = window as unknown as {
              opfs_load_file?: (p: string) => Promise<{ ok: boolean; value?: string }>;
            };
            return w.opfs_load_file?.("scenes/DemoPlataformas.scene.json");
          });
          return res?.ok ? (res.value ?? "") : "";
        },
        { timeout: 30_000, message: "saved scene in OPFS contains the new entity" },
      )
      .toContain(PROBE_NAME);
    console.log("[task522] OPFS scene bytes contain the saved entity");

    // 4b. Reopen: full reload. Boot restores the persisted project
    // before publishing readiness (engine-bridge TASK-357), so the
    // hierarchy must show the entity again with no test bridge —
    // the production bundle exposes none (DEV-gated namespace).
    await page.reload();
    await waitForEditorReady(page, 120_000);
    await expect(
      page.locator('[data-testid="hierarchy-panel"]'),
    ).toContainText(PROBE_NAME, { timeout: LOAD_TIMEOUT });
    await shot(page, "03-reopened-after-reload.png");
    console.log("[task522] entity still observable after reload + reopen");

    // 5. Gallery from the bundle.
    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.getByTestId("gallery-panel")).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(page.getByTestId("gallery-list")).toBeVisible({ timeout: LOAD_TIMEOUT });
    for (const id of GALLERY_IDS) {
      await expect(page.getByTestId(`gallery-entry-${id}`)).toBeVisible({ timeout: LOAD_TIMEOUT });
    }
    await expect(page.getByTestId("bottom-dock-badge-gallery")).toHaveText("4");

    await page.getByTestId("gallery-entry-gallery.composition-lab").click();
    await expect(page.getByTestId("gallery-detail")).toBeVisible({ timeout: LOAD_TIMEOUT });
    await expect(page.getByTestId("gallery-detail-id")).toHaveText("gallery.composition-lab");
    await expect(page.getByTestId("gallery-preview-summary")).toContainText(
      "win.txt reaches outcome=win",
    );

    await page.getByTestId("gallery-entry-gallery.platformer-kit").click();
    await expect(page.getByTestId("gallery-detail-id")).toHaveText("gallery.platformer-kit");
    await expect(page.getByTestId("gallery-detail")).toContainText(
      "installs a C09 kit package",
    );
    await shot(page, "04-gallery.png");
    console.log("[task522] gallery usable from bundle (4 entries, preview + C09 note)");

    // 6. Missing files are plain 404s, never SPA-fallback HTML/JSON.
    const missingGallery = await request.get("/gallery/nope.json");
    expect(missingGallery.status()).toBe(404);
    expect(missingGallery.headers()["content-type"]).toContain("text/plain");
    const missingSample = await request.get("/examples/demo-plataformas/nope.png");
    expect(missingSample.status()).toBe(404);
    expect(missingSample.headers()["content-type"]).toContain("text/plain");

    const leaks = requestedUrls.filter(
      (url) => url.includes(":5173") || url.includes("/src/wasm/") || url.includes("/src/main"),
    );
    expect(leaks, `no dev-server/checkout leaks: ${leaks.join(", ")}`).toEqual([]);
    console.log(
      `[task522] ${requestedUrls.length} requests, none to :5173 or /src/; missing files plain 404`,
    );
  });
});
