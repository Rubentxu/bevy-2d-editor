/**
 * TASK-785 — Instanciar un personaje reproducible desde una receta del proyecto.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port
 * via playwright.task785.config.ts):
 * - AC1: from the Gallery, preview and generate a biped character
 *   with template + size/segments/seed parameters; the preview
 *   EXECUTES the Rust blueprint generator (bones/slots/skins/
 *   clips/fingerprint/recipe shown, writes nothing), Generate
 *   writes an editable rig instance into the open document, and
 *   Open in Rigging lands in the full-window Rigging studio with
 *   the character origin (kit, version, template, seed, inputs,
 *   fingerprint) visible on the selected instance.
 * - AC2 (browser leg): the recipe forwarded to the rig bridge is
 *   the exact Rust-built recipe from the preview (kit
 *   gen.character.biped v1.0.0, seed 42, size 200); the stamped
 *   origin fingerprint in the persisted rig state equals the
 *   preview fingerprint. Native Rust parity (describe vs C09
 *   generator execution, byte reproducibility) lives in
 *   crates/editor-application/tests/character_recipe.rs.
 * - AC3 (browser leg): the generated instance is a new rig
 *   instance selected in Rigging (not a swapped template rig);
 *   atomic refusal cases are covered natively in the same file.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task785-character-recipe-scene",
  name: "Task785 Character Recipe Scene",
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

test.describe("TASK-785 character recipe generation", () => {
  test("preview executes the blueprint, generate stamps the origin, Rigging shows it", async ({
    page,
  }) => {
    await bootEditor(page);

    // The document starts rig-free: generation must create the
    // rig (bridge-observed), not edit a pre-existing template rig.
    const before = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_rig_studio();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return parsed?.state ?? null;
    });
    expect(before).toBeNull();

    await page.getByTestId("bottom-dock-tab-gallery").click();
    await expect(page.getByTestId("gallery-panel")).toBeVisible();
    await page.getByTestId("gallery-entry-gallery.character-biped").click();

    await expect(page.getByTestId("gallery-detail-id")).toHaveText(
      "gallery.character-biped",
    );
    await expect(page.getByTestId("gallery-character-template")).toContainText(
      "biped",
    );
    // Schema defaults seed the parameter drafts (kit v1.0.0:
    // size 180, segments 2); the panel seed draft defaults to 42.
    await expect(page.getByTestId("gallery-character-size")).toHaveValue("180");
    await expect(page.getByTestId("gallery-character-segments")).toHaveValue(
      "2",
    );
    await expect(page.getByTestId("gallery-seed-input")).toHaveValue("42");

    // Re-preview with explicit parameters: the preview executes
    // the Rust generator and reports the verifiable output.
    await page.getByTestId("gallery-character-size").fill("200");
    await page.getByTestId("gallery-repreview").click();
    await expect(page.getByTestId("gallery-character-preview")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("gallery-preview-ready")).toContainText(
      "Ready to instantiate",
    );
    await expect(page.getByTestId("gallery-character-facts")).toContainText(
      "bones",
    );
    await expect(page.getByTestId("gallery-character-facts")).toContainText(
      "walk",
    );
    await expect(page.getByTestId("gallery-character-recipe")).toContainText(
      "gen.character.biped",
    );
    await expect(page.getByTestId("gallery-character-recipe")).toContainText(
      "seed 42",
    );
    await expect(page.getByTestId("gallery-character-recipe")).toContainText(
      "size 200",
    );
    const fingerprint = (
      await page.getByTestId("gallery-character-fingerprint").innerText()
    )
      .replace("Output fingerprint:", "")
      .trim();
    expect(fingerprint).toMatch(/^[0-9a-f]{64}$/);

    // Generate: one high-level recipe call into the rig bridge.
    await page.getByTestId("gallery-generate-character").click();
    await expect(page.getByTestId("gallery-character-generated")).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.getByTestId("gallery-character-generated")).toContainText(
      "gen.character.biped",
    );

    // The persisted rig state carries the same origin record the
    // preview advertised (kit, version, seed, inputs, fingerprint).
    const persisted = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_rig_studio();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      const state = parsed?.state;
      const selected = state?.instances?.find(
        (i: any) => i.id === state?.selected_instance,
      );
      return selected?.character_origin ?? null;
    });
    expect(persisted).not.toBeNull();
    expect(persisted.kit_id).toBe("gen.character.biped");
    expect(persisted.kit_version).toBe("1.0.0");
    expect(persisted.template).toBe("biped");
    expect(persisted.seed).toBe(42);
    expect(persisted.size).toBe(200);
    expect(persisted.output_fingerprint).toBe(fingerprint);

    // Open in Rigging: full-window studio, origin identity visible.
    await page.getByTestId("gallery-open-rigging").click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
    );
    await expect(page.getByTestId("rig-studio-panel")).toBeVisible();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
    const origin = page.getByTestId("rig-character-origin");
    await expect(origin).toBeVisible({ timeout: 30_000 });
    await expect(origin).toHaveAttribute("data-kit-id", "gen.character.biped");
    await expect(origin).toHaveAttribute("data-kit-version", "1.0.0");
    await expect(origin).toHaveAttribute("data-template", "biped");
    await expect(origin).toHaveAttribute("data-seed", "42");
    await expect(origin).toHaveAttribute("data-fingerprint", fingerprint);
    await expect(origin).toHaveAttribute(
      "data-gallery-entry",
      "gallery.character-biped",
    );
    await expect(origin).toContainText("Character origin:");
    await expect(origin).toContainText("size 200");

    // Return to the scene shell; the generated rig persists there.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
      timeout: 30_000,
    });
  });
});
