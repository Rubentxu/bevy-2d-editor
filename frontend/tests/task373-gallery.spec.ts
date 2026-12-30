import { expect, Page, test } from "@playwright/test";
import { tmpdir } from "os";
import { join } from "path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * TASK-373 — Gallery tab in the BottomDock consuming the
 * TASK-370 read lane (listGallery/describeGallery/previewGallery
 * over `/gallery/...` manifests served by repoStaticPlugin).
 *
 * Proves against the real dev server:
 *   - the WASM gallery exports are registered on window;
 *   - the panel lists the 6 shipped entries by literal id/title;
 *   - selecting an entry renders its describe + preview with
 *     the bridge honesty notes verbatim (SceneDocument full
 *     validation NOT_RUN, test_ref/artifacts NOT_RUN);
 *   - TASK-376: that propose action sits visible at the top of the
 *     detail (inside the dock viewport, primary-button size);
 *   - TASK-375: the example-scene entry proposes a typed
 *     CreateGallerySceneFile ChangeSet (visible in the Workbench,
 *     never applied by the panel); kit/generator entries declare
 *     the C09 native-only limit instead of a button;
 *   - a broken manifest fetch is a visible error with its cause
 *     (never a fake empty list), and retry recovers;
 *   - a genuinely empty listing (forced via route fulfilment)
 *     shows the honest empty state, distinct from the error.
 */

const ENTRIES = [
  {
    id: "gallery.character-biped",
    title: "Biped character generator (seeded rig candidates)",
  },
  {
    id: "gallery.character-creature",
    title: "Creature character generator (seeded rig candidates)",
  },
  {
    id: "gallery.composition-lab",
    title: "Composition Lab (explorer, two creatures, score gate)",
  },
  {
    id: "gallery.platformer-fragment",
    title: "Platformer level fragment generator",
  },
  {
    id: "gallery.platformer-kit",
    title: "Platformer kit (player, patrol enemy, pickups)",
  },
  {
    id: "gallery.nivel-editable",
    title: "Nivel editable KIT-03 (héroe, tres semillas y salida)",
  },
] as const;

async function openGalleryTab(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await waitForEditorReady(page);
  await page.getByTestId("bottom-dock-tab-gallery").click();
  await expect(page.getByTestId("gallery-panel")).toBeVisible();
}

test.describe("TASK-373 gallery panel", { tag: ["@full"] }, () => {
  test("bridge exports exist and the 6 real entries are listed by literal name", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);

    const exportsPresent = await page.evaluate(() => {
      const w = window as unknown as Record<string, unknown>;
      return {
        list: typeof (w as any).__editorTest__.scene_gallery_list,
        describe: typeof (w as any).__editorTest__.scene_gallery_describe,
        preview: typeof (w as any).__editorTest__.scene_gallery_preview,
      };
    });
    expect(exportsPresent).toEqual({
      list: "function",
      describe: "function",
      preview: "function",
    });

    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.getByTestId("gallery-panel")).toBeVisible();
    await expect(page.getByTestId("gallery-list")).toBeVisible();

    for (const entry of ENTRIES) {
      const row = page.getByTestId(`gallery-entry-${entry.id}`);
      await expect(row).toBeVisible();
      await expect(row).toContainText(entry.title);
      await expect(row).toContainText(entry.id);
    }

    await expect(page.getByTestId("bottom-dock-badge-gallery")).toHaveText("6");
    await expect(page.getByTestId("gallery-instantiate-note")).toContainText(
      "Example-scene entries can be proposed as a ChangeSet",
    );

    await page.screenshot({
      path: join(tmpdir(), "task373-gallery-list.png"),
    });
  });

  test("scene entry preview is legible and keeps every bridge honesty note", async ({
    page,
  }) => {
    await openGalleryTab(page);
    await expect(page.getByTestId("gallery-list")).toBeVisible();

    await page.getByTestId("gallery-entry-gallery.composition-lab").click();

    await expect(page.getByTestId("gallery-detail")).toBeVisible();
    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.composition-lab",
    );
    await expect(page.getByTestId("gallery-detail-title")).toHaveText(
      "Composition Lab (explorer, two creatures, score gate)",
    );
    await expect(page.getByTestId("gallery-preview-summary")).toContainText(
      "win.txt reaches outcome=win score=2/2 at tick 19",
    );
    await expect(page.getByTestId("gallery-derived-facts")).toContainText(
      "scene 'composition-lab'",
    );

    // Honesty notes survive verbatim: full SceneDocument
    // validation, test_ref probe and artifact probes are NOT_RUN
    // on the browser read lane.
    const notes = page.getByTestId("gallery-notes");
    await expect(notes).toContainText(
      "scene document structure was not validated on this path",
    );
    await expect(notes).toContainText(
      "test_ref existence was not probed on this path (NOT_RUN)",
    );
    await expect(notes).toContainText(
      "preview artifacts were not probed on this path (NOT_RUN)",
    );

    await expect(page.getByTestId("gallery-preview-section")).toBeVisible();
    await expect(page.getByTestId("gallery-preview-ready")).toBeVisible();
    await expect(page.getByTestId("gallery-preview-notes")).toContainText(
      "preview writes nothing",
    );
    await expect(page.getByTestId("gallery-preview-target")).toContainText(
      "scenes/composition-lab.scene.json",
    );

    // TASK-375: the scene entry offers the propose-instantiate
    // action (ChangeSet proposal, Workbench approval — never a
    // direct apply from the panel).
    await expect(page.getByTestId("gallery-instantiate")).toBeVisible();
    await expect(page.getByTestId("gallery-instantiate")).toBeEnabled();
    await expect(
      page.getByTestId("gallery-instantiate-unsupported"),
    ).toHaveCount(0);
    await expect(page.getByTestId("gallery-instantiate-note")).toBeVisible();

    // TASK-376: the action is visible without scrolling the dock —
    // fully inside the dock content viewport on the first screen
    // after opening the preview — as a primary-size button (the old
    // buried button measured 119x18px and read as plain text), and
    // it exists exactly once (moved up, not duplicated below).
    await expect(page.getByTestId("gallery-instantiate")).toHaveCount(1);
    await expect(page.getByTestId("gallery-instantiate-section")).toHaveCount(
      1,
    );
    const instantiateBox = await page
      .getByTestId("gallery-instantiate")
      .boundingBox();
    const dockBox = await page.locator(".bottom-dock-content").boundingBox();
    expect(instantiateBox).not.toBeNull();
    expect(dockBox).not.toBeNull();
    expect(instantiateBox!.y).toBeGreaterThanOrEqual(dockBox!.y);
    expect(instantiateBox!.y + instantiateBox!.height).toBeLessThanOrEqual(
      dockBox!.y + dockBox!.height,
    );
    expect(instantiateBox!.height).toBeGreaterThanOrEqual(28);

    await page.screenshot({
      path: join(tmpdir(), "task373-gallery-preview.png"),
    });
  });

  test("generator entry preview probes the store with its seed", async ({
    page,
  }) => {
    await openGalleryTab(page);
    await expect(page.getByTestId("gallery-list")).toBeVisible();

    await page.getByTestId("gallery-entry-gallery.platformer-kit").click();

    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.platformer-kit",
    );
    await expect(page.getByTestId("gallery-preview-summary")).toContainText(
      "The kit registers player/enemy/platform/pickup builders",
    );
    await expect(page.getByTestId("gallery-preview-effects")).toContainText(
      "install kit 'kit.platformer'",
    );
    await expect(page.getByTestId("gallery-notes")).toContainText("NOT_RUN");

    // TASK-375: kit entries declare the native-only limit in place
    // of an instantiate button (C09 registry install, no safe
    // document-ChangeSet inverse).
    await expect(
      page.getByTestId("gallery-instantiate-unsupported"),
    ).toBeVisible();
    await expect(
      page.getByTestId("gallery-instantiate-unsupported"),
    ).toContainText("native gallery-instantiate");
    await expect(page.getByTestId("gallery-instantiate")).toHaveCount(0);

    await page.getByTestId("gallery-entry-gallery.character-creature").click();
    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.character-creature",
    );
    await expect(page.getByTestId("gallery-seed-input")).toBeVisible();
    await expect(page.getByTestId("gallery-preview-seed")).toHaveText(
      "Seed: 42",
    );
    await expect(page.getByTestId("gallery-preview-ready")).toContainText(
      "Ready to instantiate (preview writes nothing).",
    );
    // TASK-375: generator entries declare the same native-only
    // limit (C09 generator registry install).
    await expect(
      page.getByTestId("gallery-instantiate-unsupported"),
    ).toBeVisible();
    await expect(page.getByTestId("gallery-instantiate")).toHaveCount(0);
  });

  test("TASK-375 composition-lab proposes a ChangeSet visible in the Workbench", async ({
    page,
  }) => {
    await openGalleryTab(page);
    await expect(page.getByTestId("gallery-list")).toBeVisible();

    await page.getByTestId("gallery-entry-gallery.composition-lab").click();
    await expect(page.getByTestId("gallery-preview-ready")).toBeVisible();

    const instantiate = page.getByTestId("gallery-instantiate");
    await expect(instantiate).toBeEnabled();
    await instantiate.click();

    // The panel proposes only: it names the pending ChangeSet and
    // sends the user to the Workbench for approval.
    const proposed = page.getByTestId("gallery-instantiate-proposed");
    await expect(proposed).toBeVisible();
    await expect(proposed).toContainText("Proposed ChangeSet");

    await page.getByTestId("bottom-dock-tab-workbench").click();
    await expect(page.getByTestId("change-workbench")).toBeVisible();
    await expect(page.getByTestId("change-workbench")).toContainText(
      "Instantiate gallery entry gallery.composition-lab to scenes/composition-lab.scene.json",
    );
    await expect(page.getByTestId("change-workbench")).toContainText("1 op");

    // Expand the pending card: the typed op is inspectable before
    // approval (never applied by the gallery panel itself).
    await page
      .getByTestId("change-workbench")
      .getByRole("button", { name: "Expand", exact: true })
      .click();
    await expect(page.getByTestId("change-workbench")).toContainText(
      "CreateGallerySceneFile",
    );

    await page.screenshot({
      path: join(tmpdir(), "task375-gallery-instantiate-workbench.png"),
    });
  });

  test("broken manifest fetch shows a visible error with cause, retry recovers", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.route("**/gallery/index.json", async (route) => {
      await route.fulfill({
        status: 500,
        contentType: "application/json",
        body: JSON.stringify({ boom: true }),
      });
    });

    await page.getByTestId("bottom-dock-tab-gallery").click();

    const error = page.getByTestId("gallery-error");
    await expect(error).toBeVisible();
    await expect(error).toContainText("Couldn't load the gallery manifests");
    await expect(page.getByTestId("gallery-error-detail")).toContainText(
      "gallery index fetch failed: GET /gallery/index.json -> 500",
    );
    await expect(page.getByTestId("gallery-empty")).toHaveCount(0);
    await expect(page.getByTestId("gallery-list")).toHaveCount(0);

    await page.unroute("**/gallery/index.json");
    await page.getByTestId("gallery-retry").click();

    await expect(page.getByTestId("gallery-list")).toBeVisible();
    for (const entry of ENTRIES) {
      await expect(page.getByTestId(`gallery-entry-${entry.id}`)).toBeVisible();
    }

    await page.screenshot({
      path: join(tmpdir(), "task373-gallery-error-retry.png"),
    });
  });

  test("genuinely empty listing shows the honest empty state, not an error", async ({
    page,
  }) => {
    await page.goto("/?skip-welcome=1");
    await waitForEditorReady(page);
    await page.route("**/gallery/index.json", async (route) => {
      await route.fulfill({
        status: 200,
        contentType: "application/json",
        body: JSON.stringify({ manifests: [] }),
      });
    });

    await page.getByTestId("bottom-dock-tab-gallery").click();

    await expect(page.getByTestId("gallery-empty")).toBeVisible();
    await expect(page.getByTestId("gallery-empty")).toContainText(
      "No gallery entries found.",
    );
    await expect(page.getByTestId("gallery-error")).toHaveCount(0);
    await expect(page.getByTestId("gallery-list")).toHaveCount(0);
  });
});
