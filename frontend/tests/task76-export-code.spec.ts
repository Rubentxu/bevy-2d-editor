import { test, expect, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

/**
 * task76-export-code (TASK-76) — export_code bridge shape reaches the modal.
 *
 * Root cause (verified in TASK-70): the Rust `export_code` binding used
 * `serde_wasm_bindgen::to_value`, which materializes a JS `Map` with no
 * `.source` property — the Export Rust modal textarea was always empty.
 * The binding now returns a JSON string (same envelope as
 * `get_texture_profile`) and `services/code-export.ts` is the single
 * conversion point that parses it into `{ source, warnings }`.
 *
 * Real flow: seed a scene with a supported entity (Hero76: Name +
 * Transform2D) and an unsupported component (mystery.Bar) through
 * `load_scene_json`, read the bridge return directly (must be a JSON
 * string whose parsed `.source` is derived from the seeded scene and
 * whose warnings carry `entity_stable_id`), then open the real export
 * modal via the topbar button and assert the textarea and the warnings
 * list show that same content.
 *
 * Config: playwright.task76.config.ts (port 5248).
 */

const WASM_LOAD_TIMEOUT = 120_000;

const SCENE = {
  version: "0.1",
  scene_id: "t76-scene",
  name: "t76-scene",
  entities: [
    {
      id: "t76-hero",
      name: "Hero76",
      components: [
        { type_id: "editor.Name", values: { name: "Hero76" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 12, y: 34 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        { type_id: "mystery.Bar", values: { baz: 1 } },
      ],
    },
    {
      id: "t76-sidekick",
      name: "Sidekick76",
      components: [{ type_id: "editor.Name", values: { name: "Sidekick76" } }],
    },
  ],
};

async function boot(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.load_scene_json === "function" &&
      typeof (window as any).__editorTest__.export_code === "function" &&
      typeof (window as any).__editorTest__.get_scene_snapshot === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

test.describe("TASK-76 export_code shape", () => {
  test("bridge returns JSON string with .source and warnings; modal shows both", async ({
    page,
  }) => {
    test.setTimeout(600_000);

    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await boot(page);

    await page.evaluate(
      (scene) => (window as any).__editorTest__.load_scene_json(JSON.stringify(scene)),
      SCENE,
    );

    // Bridge contract (AC2): JSON string, parsed `.source` derived from
    // the seeded scene, warnings carry entity_stable_id (AC3 data path).
    const bridge = await page.evaluate(async (sceneJson: string) => {
      const raw = await (window as any).__editorTest__.export_code(sceneJson);
      return {
        rawType: typeof raw,
        parsed:
          typeof raw === "string"
            ? JSON.parse(raw)
            : { __nonString: Object.prototype.toString.call(raw) },
      };
    }, JSON.stringify(SCENE));

    expect(bridge.rawType).toBe("string");
    expect(bridge.parsed.source).toContain("use bevy::prelude::*;");
    expect(bridge.parsed.source).toContain("pub struct ScenePlugin");
    expect(bridge.parsed.source).toContain("Hero76");
    expect(bridge.parsed.source).toContain("Sidekick76");

    const warnings = bridge.parsed.warnings as Array<{
      entity_stable_id: string | null;
      component_type_id: string | null;
      message: string;
    }>;
    const mystery = warnings.find((w) => w.component_type_id === "mystery.Bar");
    expect(mystery, JSON.stringify(warnings)).toBeDefined();
    expect(mystery?.entity_stable_id).toBe("t76-hero");
    expect(mystery?.message).toContain("mystery.Bar");

    // Real UI flow (AC1 + AC3): File menu → Export Rust… opens the modal.
    await page.click('[data-testid="menu-file"] .menu-trigger');
    await page.click('[data-testid="export-rs-btn"]');
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 10_000,
    });

    const sourceLocator = page.locator('[data-testid="export-rs-source"]');
    await expect(sourceLocator).toBeVisible();
    await expect
      .poll(async () => sourceLocator.inputValue(), { timeout: 15_000 })
      .toContain("Hero76");
    const source = await sourceLocator.inputValue();
    expect(source).toContain("pub struct ScenePlugin");
    expect(source).toContain("Sidekick76");

    await expect(
      page.locator('[data-testid="export-rs-warnings"]'),
    ).toBeVisible();
    await expect(page.locator('[data-testid="export-rs-warning"]')).toHaveCount(
      warnings.length,
    );
    await expect(
      page.locator('[data-testid="export-rs-warning"]').first(),
    ).toContainText("mystery.Bar");

    expect(pageErrors).toEqual([]);
  });
});
