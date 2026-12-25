import { test, expect } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

/**
 * TASK-15 typed TS–WASM API spike: route (b) adopted for `scene_rename`.
 *
 * Real-WASM falsation: renaming a nonexistent scene id must throw a typed
 * JS object `{ code: "NOT_FOUND", message }` across Rust → wasm-bindgen →
 * TS — not a JSON string the caller has to parse, and not a bare
 * untagged throw. Success path must stay a plain string passthrough.
 */
test.describe("TASK-15 typed scene_rename (route b)", {
  tag: ["@persistence", "@domain"],
}, () => {
  test.beforeEach(async ({ page }) => {
    await page.goto("/?skip-welcome=1");
    await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
      timeout: WASM_LOAD_TIMEOUT,
    });
    await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
    await page.waitForFunction(
      () =>
        typeof (window as any).__editorTest__.scene_create === "function" &&
        typeof (window as any).__editorTest__.scene_rename === "function" &&
        typeof (window as any).__editorTest__.list_scenes_extended === "function",
      { timeout: WASM_LOAD_TIMEOUT },
    );
  });

  test("rename existing scene returns the new name (string passthrough)", async ({
    page,
  }) => {
    const result = await page.evaluate(async () => {
      const w = window as any;
      const created = await (w as any).__editorTest__.scene_create("Task15ProbeScene");
      const renamed = await (w as any).__editorTest__.scene_rename(created, "Task15ProbeRenamed");
      const scenes = await (w as any).__editorTest__.list_scenes_extended();
      return {
        created,
        renamed,
        renamedType: typeof renamed,
        names: scenes.map((s: any) => s.name),
      };
    });
    expect(result.created).toBe("Task15ProbeScene");
    expect(result.renamed).toBe("Task15ProbeRenamed");
    expect(result.renamedType).toBe("string");
    expect(result.names).toContain("Task15ProbeRenamed");
    expect(result.names).not.toContain("Task15ProbeScene");
  });

  test("rename nonexistent scene id throws typed NOT_FOUND object", async ({
    page,
  }) => {
    const result = await page.evaluate(() => {
      const w = window as any;
      try {
        const returned = (w as any).__editorTest__.scene_rename(
          "definitely-not-a-scene-xyz",
          "Nope",
        );
        return { threw: false, returned: String(returned) };
      } catch (e: any) {
        return {
          threw: true,
          typeofError: typeof e,
          isObject: e instanceof Object,
          code: e?.code,
          message: e?.message,
          stringified: String(e),
        };
      }
    });
    expect(result.threw).toBe(true);
    // Typed-error proof: a discriminable object, not a JSON string.
    expect(result.typeofError).toBe("object");
    expect(result.isObject).toBe(true);
    expect(result.code).toBe("NOT_FOUND");
    expect(result.message).toContain("definitely-not-a-scene-xyz");
    expect(result.stringified).not.toContain('"code"');
  });
});
