/**
 * TASK-808 — Abrir la procedencia de una pieza reutilizable
 * desde el resultado.
 *
 * Drives the real editor over the Rust/WASM engine (own vite
 * port via playwright.task808.config.ts):
 * - AC1 (browser leg): after generating a character from the
 *   Gallery (TASK-785 result), the result names its provenance
 *   chain — instance, definition, kit+version, template, seed,
 *   inputs, output fingerprint — and offers the recorded
 *   gallery source entry by identity.
 * - AC3 (browser leg): opening the source reuses the
 *   read-only describe/preview path; the persisted rig state
 *   is deep-equal afterwards and still holds exactly one
 *   generated instance — viewing provenance did not
 *   regenerate, write, or replace manual instance state.
 *
 * The receipt-vs-materialized contrast and missing-dependency
 * identity rules are native legs in
 * crates/editor-application/tests/character_provenance808.rs
 * and the editor-model provenance unit tests; this spec is
 * the focal GUI witness for the GalleryPanel entry point.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task808-provenance-scene",
  name: "Task808 Provenance Scene",
  entities: [
    {
      id: "hero-anchor",
      name: "Hero Anchor",
      components: [
        { type_id: "editor.Name", values: { name: "Hero Anchor" } },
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

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.evaluate(() => {
    document.querySelector('[data-testid="welcome-overlay"]')?.remove();
  });
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-hero-anchor"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function rigSnapshot(page: Page) {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    const state = parsed?.state;
    return {
      definitions: (state?.definitions ?? []).map((d: any) => d.id),
      instances: (state?.instances ?? []).map((i: any) => ({
        id: i.id,
        definition_id: i.definition_id,
        character_origin: i.character_origin ?? null,
      })),
    };
  });
}

test.describe("TASK-808 provenance from the generated result", () => {
  test("chain is named from the result and opening the source writes nothing", async ({
    page,
  }) => {
    await bootEditor(page);

    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.getByTestId("gallery-panel")).toBeVisible();
    await page.getByTestId("gallery-entry-gallery.character-biped").click();
    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.character-biped",
    );
    await page.getByTestId("gallery-character-size").fill("200");
    await page.getByTestId("gallery-repreview").click();
    await expect(page.getByTestId("gallery-character-preview")).toBeVisible({
      timeout: 30_000,
    });
    const fingerprint = (
      await page.getByTestId("gallery-character-fingerprint").innerText()
    )
      .replace("Output fingerprint:", "")
      .trim();
    expect(fingerprint).toMatch(/^[0-9a-f]{64}$/);

    await page.getByTestId("gallery-generate-character").click();
    await expect(page.getByTestId("gallery-character-generated")).toBeVisible({
      timeout: 30_000,
    });

    // AC1: the result itself names the provenance chain and
    // the recorded source entry, by identity.
    const chain = page.getByTestId("gallery-provenance-chain");
    await expect(chain).toBeVisible();
    await expect(chain).toContainText("gen.character.biped");
    await expect(chain).toContainText("seed 42");
    await expect(chain).toContainText("size 200");
    await expect(chain).toContainText(fingerprint);
    await expect(
      page.getByTestId("gallery-provenance-open-source"),
    ).toBeVisible();
    await expect(page.getByTestId("gallery-provenance-note")).toContainText(
      "never regenerates or writes",
    );

    const before = await rigSnapshot(page);
    expect(before.instances).toHaveLength(1);
    expect(before.instances[0].character_origin?.output_fingerprint).toBe(
      fingerprint,
    );

    // AC3: open the source (read-only describe/preview path),
    // then read the persisted rig state back — deep-equal,
    // still one instance, no regeneration on view change.
    await page.getByTestId("gallery-provenance-open-source").click();
    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.character-biped",
    );
    await expect(page.getByTestId("gallery-character-preview")).toBeVisible({
      timeout: 30_000,
    });
    // Re-selecting the entry re-previews with schema-default
    // parameter drafts (existing TASK-785 behavior), so the
    // preview fingerprint may differ from generation-time; the
    // persisted instance below is the provenance assertion.

    const after = await rigSnapshot(page);
    expect(after).toEqual(before);
  });
});
