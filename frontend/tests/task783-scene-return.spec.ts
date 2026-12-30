/**
 * TASK-783 — conservar selección y transformaciones al regresar a Escena.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task783.config.ts):
 * - AC1: select by hierarchy and by viewport, gizmo-drag the entity,
 *   edit a component in the Inspector, round-trip through the Rigging
 *   Studio (keyboard entry Ctrl+Shift+G, wheel over the studio must
 *   not zoom the hidden scene, Escape exit). On return the transform
 *   (exactly the dragged+edited values — movement applied ONCE, not
 *   twice), the camera framing (zoom+pan style) and the selection
 *   (hierarchy + Inspector) are all recovered, focus lands on the
 *   Scene document tab, and the drag still undoes as ONE Batch unit.
 * - AC2: under a rotated (π) and scaled (×3) parent, a canvas drag of
 *   the child stores the own translation that `component.set_field`
 *   writes and `entity.get` reads back on the same starting document
 *   (editor-scene-cli), and composing that stored pair through the
 *   parent affine reproduces the dragged-to world point. One undo
 *   restores the pre-drag own pair (one gesture = one undoable unit).
 * - AC3: an entity deleted behind the studio (via the bridge) comes
 *   back honest — no stale selection, empty Inspector. With the
 *   bridge fallen (dispatch binding absent), adding a component
 *   surfaces the typed unavailable error, renders no card and leaves
 *   the snapshot untouched; restoring the bridge makes the same pick
 *   really land (verified in the snapshot) before any success.
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const SCENE_REL = "scenes/main.scene.json";

const HERO_SCENE = {
  version: "0.1",
  scene_id: "task783-hero",
  name: "Task783 Hero",
  entities: [
    {
      id: "hero783",
      name: "Hero783",
      components: [
        { type_id: "editor.Name", values: { name: "Hero783" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 12, y: -8 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        { type_id: "editor.Sprite2D", values: {} },
      ],
    },
  ],
};

// Parent rot π, scale ×3 at (100,50); child own (20,0).
// Composed child world = (100,50) + R(π)·S(3)·(20,0) = (40,50).
// The former translation-only picking centre was (120,50).
const PARENT_CHILD_SCENE = {
  version: "0.1",
  scene_id: "task783-parent-child",
  name: "Task783 Parent Child",
  entities: [
    {
      id: "parent783",
      name: "Parent783",
      components: [
        { type_id: "editor.Name", values: { name: "Parent783" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 100, y: 50 },
            rotation: Math.PI,
            scale: { x: 3, y: 3 },
          },
        },
        { type_id: "editor.Sprite2D", values: {} },
      ],
    },
    {
      id: "child783",
      name: "Child783",
      parent: "parent783",
      components: [
        { type_id: "editor.Name", values: { name: "Child783" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 20, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        { type_id: "editor.Sprite2D", values: {} },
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
      typeof (window as any).__editorTest__?.load_scene_json === "function" &&
      typeof (window as any).__editorTest__?.dispatch_command === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function loadScene(
  page: Page,
  scene: unknown,
  rowId: string,
): Promise<void> {
  await page.evaluate((s) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(s));
  }, scene);
  await expect(
    page.locator(`[data-testid="hierarchy-entity-${rowId}"]`),
  ).toBeVisible({ timeout: 30_000 });
}

async function sceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

function translationOf(snap: any, id: string) {
  const e = snap.entities.find((x: any) => x.id === id);
  const c = e?.components?.find((c: any) =>
    String(c.type_id).endsWith("Transform2D"),
  );
  return c?.values?.translation as { x: number; y: number } | undefined;
}

async function canvasGeometry(page: Page) {
  return page.evaluate(() => {
    const container = document.querySelector(".canvas-container");
    const transformEl = document.querySelector(".canvas-transform");
    const r = container?.getBoundingClientRect();
    const style = transformEl?.getAttribute("style") ?? "";
    const m =
      /translate\((-?[\d.]+)px,\s*(-?[\d.]+)px\)\s*scale\((-?[\d.]+)\)/.exec(
        style,
      );
    return {
      left: r?.left ?? 0,
      top: r?.top ?? 0,
      width: r?.width ?? 0,
      height: r?.height ?? 0,
      panX: m ? Number(m[1]) : 0,
      panY: m ? Number(m[2]) : 0,
      zoom: m ? Number(m[3]) : 1,
    };
  });
}

function worldToClient(
  g: Awaited<ReturnType<typeof canvasGeometry>>,
  world: { x: number; y: number },
) {
  return {
    x: g.left + g.panX + (g.width / 2 + world.x) * g.zoom,
    y: g.top + g.panY + (g.height / 2 - world.y) * g.zoom,
  };
}

/** Real mouse drag between two world points on the Edit canvas. */
async function dragWorld(
  page: Page,
  fromWorld: { x: number; y: number },
  toWorld: { x: number; y: number },
): Promise<void> {
  const g = await canvasGeometry(page);
  const from = worldToClient(g, fromWorld);
  const to = worldToClient(g, toWorld);
  await page.mouse.move(from.x, from.y);
  await page.mouse.down();
  await page.mouse.move(to.x, to.y, { steps: 12 });
  await page.mouse.up();
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return el?.getAttribute?.("data-testid") ?? null;
  });
}

async function canvasTransformStyle(page: Page): Promise<string> {
  return page
    .locator(".canvas-transform")
    .evaluate((el) => el.getAttribute("style") ?? "");
}

// ── editor-scene-cli parity helpers (TASK-758 pattern) ──────────────────
function resolveSceneCli(): string {
  const candidates = [
    process.env.EDITOR_SCENE_CLI,
    process.env.CARGO_TARGET_DIR
      ? path.join(process.env.CARGO_TARGET_DIR, "debug/editor-scene-cli")
      : undefined,
    path.join(REPO, "target/debug/editor-scene-cli"),
    path.join(REPO, "target/release/editor-scene-cli"),
  ].filter((p): p is string => !!p);
  const found = candidates.find((p) => fs.existsSync(p));
  if (!found) {
    throw new Error(
      "editor-scene-cli binary not found; set EDITOR_SCENE_CLI or CARGO_TARGET_DIR",
    );
  }
  return found;
}

function parseEnvelope(text: string): any {
  for (const line of text.split("\n")) {
    const trimmed = line.trim();
    if (!trimmed.startsWith("{")) continue;
    try {
      const parsed = JSON.parse(trimmed);
      if (parsed && typeof parsed === "object" && "ok" in parsed) return parsed;
    } catch {
      // keep scanning lines (warnings may precede the JSON envelope)
    }
  }
  return null;
}

function cliOk(argv: string[]): any {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  const env = parseEnvelope(r.stdout ?? "");
  expect(
    r.status,
    `editor-scene-cli ${argv[0]} exit 0 (stderr: ${(r.stderr ?? "").slice(0, 300)})`,
  ).toBe(0);
  expect(env?.ok, `editor-scene-cli ${argv[0]} envelope ok:true`).toBe(true);
  return env;
}

function cliProjectWithSnapshot(snapshot: unknown): string {
  const dir = fs.mkdtempSync(path.join(os.tmpdir(), "t783-cli-"));
  cliOk([
    "create",
    "--project-dir",
    dir,
    "--path",
    SCENE_REL,
    "--scene-id",
    "task783",
    "--name",
    "Task783",
  ]);
  fs.writeFileSync(
    path.join(dir, SCENE_REL),
    JSON.stringify(snapshot, null, 2) + "\n",
  );
  return dir;
}

function cliEntityTranslation(projectDir: string, id: string) {
  const env = cliOk([
    "entity-get",
    "--project-dir",
    projectDir,
    "--path",
    SCENE_REL,
    "--id",
    id,
  ]);
  const comp = (env.entity.components as any[]).find((c) =>
    String(c.type_id).endsWith("Transform2D"),
  );
  return comp.values.translation as { x: number; y: number };
}

test.describe("TASK-783 selection and transforms survive the studio return", () => {
  test("AC1: hierarchy+viewport select, gizmo drag, Inspector edit, studio round-trip applies the movement exactly once", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadScene(page, HERO_SCENE, "hero783");

    // Select by hierarchy.
    const row = page.locator('[data-testid="hierarchy-entity-hero783"]');
    await row.click();
    await expect(row).toHaveAttribute("aria-selected", "true");
    await expect(
      page.locator('[data-testid="field-translation-x"]'),
    ).toBeVisible({ timeout: 15_000 });

    // Camera framing to preserve: zoom in twice + wheel pan.
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    const canvasBox = await page.locator(".canvas-container").boundingBox();
    expect(canvasBox).not.toBeNull();
    await page.mouse.move(
      canvasBox!.x + canvasBox!.width / 2,
      canvasBox!.y + canvasBox!.height / 2,
    );
    await page.mouse.wheel(0, -120);
    const framingBefore = await canvasTransformStyle(page);
    expect(framingBefore).toContain("translate(");

    // Select by viewport: deselect (Escape), then click the entity on
    // the canvas at its rendered world position.
    await page.keyboard.press("Escape");
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 15_000,
    });
    const geo = await canvasGeometry(page);
    const heroClient = worldToClient(geo, { x: 12, y: -8 });
    await page.mouse.move(heroClient.x, heroClient.y);
    await page.mouse.down();
    await page.mouse.up();
    await expect(row).toHaveAttribute("aria-selected", "true", {
      timeout: 15_000,
    });
    expect(
      translationOf(await sceneSnapshot(page), "hero783"),
      "viewport click selects without moving",
    ).toEqual({ x: 12, y: -8 });

    // Gizmo drag: world (12,-8) → (72,22) (Δ +60x, +30y).
    await dragWorld(page, { x: 12, y: -8 }, { x: 72, y: 22 });
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "hero783"), {
        timeout: 15_000,
        message: "canvas drag stored the dragged translation",
      })
      .toEqual({ x: 72, y: 22 });

    // Modify a component in the Inspector (translation.y 22 → 25,
    // Enter commits per TASK-154).
    const yInput = page.locator('[data-testid="field-translation-y"]');
    await yInput.fill("25");
    await yInput.press("Enter");
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "hero783"), {
        timeout: 15_000,
        message: "Inspector edit stored translation.y=25",
      })
      .toEqual({ x: 72, y: 25 });

    // Studio round-trip by keyboard. Wheel over the studio must not
    // zoom the hidden scene (background isolation, TASK-759).
    await page.keyboard.press("Control+Shift+G");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
      { timeout: 30_000 },
    );
    await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
    await page.mouse.move(640, 360);
    await page.mouse.wheel(0, -240);
    await page.mouse.wheel(0, 240);
    expect(
      await canvasTransformStyle(page),
      "wheel over the studio does not touch the scene camera",
    ).toBe(framingBefore);

    // Escape returns (clean studio) and focus lands on the Scene tab.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe("task27-doc-tab-scene");

    // AC1 recovery: selection, camera and transform — with the drag
    // applied exactly ONCE (72,25), never doubled (132,55).
    await expect(row).toHaveAttribute("aria-selected", "true");
    expect(await canvasTransformStyle(page), "camera framing recovered").toBe(
      framingBefore,
    );
    expect(
      translationOf(await sceneSnapshot(page), "hero783"),
      "transform recovered without double application",
    ).toEqual({ x: 72, y: 25 });

    // The Inspector shows the recovered entity's stored values
    // (reselect remounts the mount-time Vec2 drafts from the document).
    await page.keyboard.press("Escape");
    await row.click();
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="field-translation-x"]').inputValue(),
        { timeout: 15_000 },
      )
      .toBe("72");
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="field-translation-y"]').inputValue(),
        { timeout: 15_000 },
      )
      .toBe("25");

    // Undo units survived the trip: first undo reverts only the
    // Inspector edit (y 25→22), second reverts the whole drag Batch.
    await page.locator('[data-testid="undo-btn"]').dispatchEvent("click");
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "hero783"), {
        timeout: 15_000,
      })
      .toEqual({ x: 72, y: 22 });
    await page.locator('[data-testid="undo-btn"]').dispatchEvent("click");
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "hero783"), {
        timeout: 15_000,
      })
      .toEqual({ x: 12, y: -8 });
    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  test("AC2: drag under a π-rotated ×3 parent stores the own pair component.set_field writes; one undo reverts the gesture", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadScene(page, PARENT_CHILD_SCENE, "child783");

    const beforeSnap = await sceneSnapshot(page);
    expect(translationOf(beforeSnap, "child783")).toEqual({ x: 20, y: 0 });
    expect(translationOf(beforeSnap, "parent783")).toEqual({ x: 100, y: 50 });

    // Pick by viewport at the COMPOSED centre (40,50). The former
    // translation-sum centre (120,50) is 80 world units away — beyond
    // the sprite pick half-extent — so this click only selects the
    // child with composed-transform picking.
    const geo = await canvasGeometry(page);
    const childClient = worldToClient(geo, { x: 40, y: 50 });
    await page.mouse.move(childClient.x, childClient.y);
    await page.mouse.down();
    await page.mouse.up();
    await expect(
      page.locator('[data-testid="hierarchy-entity-child783"]'),
    ).toHaveAttribute("aria-selected", "true", { timeout: 15_000 });
    expect(
      translationOf(await sceneSnapshot(page), "child783"),
      "pick selects without moving",
    ).toEqual({ x: 20, y: 0 });

    // Gizmo drag by world Δ(+90, 0): composed (40,50) → (130,50).
    // Stored own must become S⁻¹·R(π)⁻¹·((130,50)-(100,50)) = (-10,0),
    // NOT the unrotated (110,0) a translation-only drag would write.
    await dragWorld(page, { x: 40, y: 50 }, { x: 130, y: 50 });
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "child783"), {
        timeout: 15_000,
        message: "drag under transformed parent stored the inverted own pair",
      })
      .toEqual({ x: -10, y: 0 });
    expect(
      translationOf(await sceneSnapshot(page), "parent783"),
      "parent untouched by the child drag",
    ).toEqual({ x: 100, y: 50 });
    const afterSnap = await sceneSnapshot(page);

    // CLI parity on the same starting document: entity.get on the
    // GUI-written document, and component.set_field replaying the
    // drag's stored pair onto the pre-drag document, agree exactly.
    const guiProject = cliProjectWithSnapshot(afterSnap);
    expect(
      cliEntityTranslation(guiProject, "child783"),
      "entity.get reads the GUI drag pair",
    ).toEqual({ x: -10, y: 0 });
    expect(cliEntityTranslation(guiProject, "parent783")).toEqual({
      x: 100,
      y: 50,
    });

    const cliProject = cliProjectWithSnapshot(beforeSnap);
    cliOk([
      "component-set-field",
      "--project-dir",
      cliProject,
      "--path",
      SCENE_REL,
      "--entity-id",
      "child783",
      "--type-id",
      "editor.Transform2D",
      "--field-path",
      "translation.x",
      "--value",
      "-10",
    ]);
    cliOk([
      "component-set-field",
      "--project-dir",
      cliProject,
      "--path",
      SCENE_REL,
      "--entity-id",
      "child783",
      "--type-id",
      "editor.Transform2D",
      "--field-path",
      "translation.y",
      "--value",
      "0",
    ]);
    expect(
      cliEntityTranslation(cliProject, "child783"),
      "component.set_field lands on the GUI drag pair",
    ).toEqual({ x: -10, y: 0 });

    // One gesture = one undoable unit: a single undo restores the
    // pre-drag own pair (a split x/y commit would restore only y).
    await page.locator('[data-testid="undo-btn"]').dispatchEvent("click");
    await expect
      .poll(async () => translationOf(await sceneSnapshot(page), "child783"), {
        timeout: 15_000,
      })
      .toEqual({ x: 20, y: 0 });
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  test("AC3: entity deleted behind the studio returns honest; fallen bridge never fakes an add-component success", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadScene(page, PARENT_CHILD_SCENE, "child783");

    // Select the child, then open the Atlas studio from the menu.
    await page.locator('[data-testid="hierarchy-entity-child783"]').click();
    await expect(
      page.locator('[data-testid="hierarchy-entity-child783"]'),
    ).toHaveAttribute("aria-selected", "true");
    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-atlas-studio"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "atlas",
      { timeout: 30_000 },
    );

    // Another surface deletes the selected entity behind the studio.
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command(
        JSON.stringify({
          command: { type: "DeleteEntity", id: "child783" },
          metadata: { authorship: "test", timestamp: 0 },
        }),
      );
    });
    await expect
      .poll(
        async () =>
          (await sceneSnapshot(page)).entities.some(
            (e: any) => e.id === "child783",
          ),
        { timeout: 15_000 },
      )
      .toBe(false);

    // Volver: no stale selection — the row is gone and the Inspector
    // is honestly empty (never a success over a deleted entity).
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(
      page.locator('[data-testid="hierarchy-entity-child783"]'),
    ).toHaveCount(0);
    await expect(page.getByText("No entity selected")).toBeVisible({
      timeout: 15_000,
    });

    // Fallen bridge: dispatch binding absent. Adding a component to
    // the (still present) parent must surface the typed unavailable
    // error, render no card and leave the snapshot untouched — no
    // success is shown before the snapshot verifies the add.
    await page.locator('[data-testid="hierarchy-entity-parent783"]').click();
    await expect(
      page.locator('[data-testid="hierarchy-entity-parent783"]'),
    ).toHaveAttribute("aria-selected", "true");
    const beforeDown = JSON.stringify(await sceneSnapshot(page));
    await page.evaluate(() => {
      const t = (window as any).__editorTest__;
      (window as any).__task783SavedDispatch = t.dispatch_command;
      t.dispatch_command = undefined;
    });
    await page.locator('[data-testid="add-component-btn-parent783"]').click();
    await page
      .locator('[data-testid="add-schema-editor.Visible"]')
      .click({ timeout: 15_000 });
    const toast = page.locator('[data-testid="toast-error"]');
    await expect(toast).toBeVisible({ timeout: 15_000 });
    await expect(toast.first()).toContainText("Add component unavailable");
    await expect(
      page.locator('[data-testid="component-editor.Visible"]'),
    ).toHaveCount(0);
    expect(
      JSON.stringify(await sceneSnapshot(page)),
      "snapshot untouched while the bridge is down",
    ).toBe(beforeDown);

    // Recovery without reload: the same pick really lands and is
    // verified in the snapshot before the card counts as success.
    await page.evaluate(() => {
      (window as any).__editorTest__.dispatch_command = (
        window as any
      ).__task783SavedDispatch;
    });
    await page.locator('[data-testid="add-component-btn-parent783"]').click();
    await page
      .locator('[data-testid="add-schema-editor.Visible"]')
      .click({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="component-editor.Visible"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect
      .poll(
        async () => {
          const snap = await sceneSnapshot(page);
          const parent = snap.entities.find((e: any) => e.id === "parent783");
          return parent?.components?.some(
            (c: any) => c.type_id === "editor.Visible",
          );
        },
        { timeout: 15_000 },
      )
      .toBe(true);
    await expect
      .poll(async () => page.locator('[data-testid="toast-error"]').count(), {
        timeout: 15_000,
        message: "error toast auto-dismissed after recovery",
      })
      .toBe(0);
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
