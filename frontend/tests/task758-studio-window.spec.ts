/**
 * TASK-758 — trabajar con el esqueleto a ventana completa desde Escena.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task758.config.ts):
 * - AC1: full-window Rigging Studio on biped 180 — 17 bones, tree,
 *   FK viewport and inspector; selecting hand_left and applying a
 *   rotation is reflected in the tree and in the FK viewport (world
 *   rotation axis from Rust FK); "Volver" keeps the scene entity
 *   selection and camera framing (zoom+pan).
 * - AC2: the GUI route is compared with the SDK/CLI operations
 *   rig.create / rig.set_bone_rotation / rig.get on the same template
 *   (same rig revisions + rig.get summary), GUI Undo restores the
 *   previous pose, and an unknown bone does not mutate on either the
 *   GUI bridge or the CLI path.
 * - AC3: menu and keyboard entry, a canceled dirty draft keeps the
 *   studio session and focus, and both 1280x720 and 1500x960 show the
 *   studio full-window with the scene editor hidden (no overlay).
 * - AC4: the shared route hosts a second destination in the same
 *   session (Atlas Studio) without duplicating editor modes or moving
 *   domain state into TypeScript.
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

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task758-scene",
  name: "Task758 Scene",
  entities: [
    {
      id: "rig-target",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 12, y: -8 },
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
    () => typeof (window as any).__editorTest__?.load_scene_json === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
}

async function loadCustomScene(page: Page): Promise<void> {
  await page.evaluate((scene) => {
    (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
  }, CUSTOM_SCENE);
  await expect(
    page.locator('[data-testid="hierarchy-entity-rig-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openStudioFromMenu(page: Page, item: string): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator(`[data-testid="${item}"]`).click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function createBiped180(page: Page): Promise<void> {
  await page.locator('[data-testid="rig-template-kind"]').selectOption("biped");
  await page.locator('[data-testid="rig-template-size"]').fill("180");
  await page.locator('[data-testid="rig-create-template"]').click();
  await expect(page.locator('[data-testid="rig-bone-hand_left"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function readRig(
  page: Page,
): Promise<{ state: any; revision: string | null }> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_rig_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return {
      state: parsed?.state ?? null,
      revision: typeof parsed?.revision === "string" ? parsed.revision : null,
    };
  });
}

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(() => {
    const el = document.activeElement as HTMLElement | null;
    return el?.getAttribute?.("data-testid") ?? null;
  });
}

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

interface CliResult {
  status: number | null;
  stdout: string;
  stderr: string;
}

function runCli(argv: string[]): CliResult {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  return {
    status: r.status,
    stdout: r.stdout ?? "",
    stderr: r.stderr ?? "",
  };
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
  const r = runCli(argv);
  const env = parseEnvelope(r.stdout);
  expect(
    r.status,
    `editor-scene-cli ${argv[0]} exit 0 (stderr: ${r.stderr.slice(0, 300)})`,
  ).toBe(0);
  expect(env?.ok, `editor-scene-cli ${argv[0]} envelope ok:true`).toBe(true);
  return env;
}

function cliErr(argv: string[]): { status: number | null; error: any } {
  const r = runCli(argv);
  const env = parseEnvelope(r.stderr) ?? parseEnvelope(r.stdout);
  expect(r.status, `editor-scene-cli ${argv[0]} must fail`).not.toBe(0);
  expect(env?.ok, `editor-scene-cli ${argv[0]} error envelope ok:false`).toBe(
    false,
  );
  return { status: r.status, error: env?.error ?? null };
}

function cliCreateProject(dir: string): void {
  cliOk([
    "create",
    "--project-dir",
    dir,
    "--path",
    SCENE_REL,
    "--scene-id",
    "task758",
    "--name",
    "Task758",
  ]);
}

async function sceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

test.describe("TASK-758 full-window studio from Scene", () => {
  test("AC1: biped 180 shows 17 bones, tree, FK viewport and inspector; hand_left rotation reflects in tree+viewport and Volver keeps entity+framing", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);

    // Scene selection + camera framing to preserve across the studio trip.
    await page.locator('[data-testid="hierarchy-entity-rig-target"]').click();
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toHaveAttribute("aria-selected", "true");
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    await page.locator('[data-testid="viewport-zoom-in"]').click();
    const canvasBox = await page.locator(".canvas-container").boundingBox();
    expect(canvasBox).not.toBeNull();
    await page.mouse.move(
      canvasBox!.x + canvasBox!.width / 2,
      canvasBox!.y + canvasBox!.height / 2,
    );
    await page.mouse.wheel(0, -120);
    const transformBefore = await page
      .locator(".canvas-transform")
      .evaluate((el) => el.getAttribute("style"));
    expect(transformBefore).toContain("translate(");

    await openStudioFromMenu(page, "menu-item-rig-studio");

    // Full-window: studio covers the viewport and the scene shell is hidden.
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
    );
    await expect(
      page.locator('[data-testid="rig-studio-panel"]'),
    ).toBeVisible();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();

    // AC1: biped 180 -> 17 bones, tree, FK viewport, inspector.
    await createBiped180(page);
    await expect(page.locator('[data-testid="rig-metrics"]')).toContainText(
      "17 bones",
    );
    const tree = page.locator('[data-testid="rig-bone-tree"]');
    await expect(tree).toBeVisible();
    await expect(tree.locator("> li")).toHaveCount(17);
    await expect(page.locator('[data-testid="rig-viewport"]')).toBeVisible();
    await expect(page.locator('[data-testid="rig-inspector"]')).toBeVisible();
    await expect(page.locator('[data-testid="rig-tree-pane"]')).toBeVisible();

    // Select hand_left and edit its rotation through the inspector.
    await page.locator('[data-testid="rig-bone-hand_left"]').click();
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("hand_left");
    await expect(
      page.locator('[data-testid="rig-bone-rotation-hand_left"]'),
    ).toContainText("rot 0.000");
    const axisBefore = await page
      .locator('[data-testid="rig-bone-axis-hand_left"]')
      .evaluate((el) => ({
        x2: el.getAttribute("x2"),
        y2: el.getAttribute("y2"),
      }));
    await page.locator('[data-testid="rig-rotation-input"]').fill("0.6");
    await page.locator('[data-testid="rig-rotation-apply"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Rotation applied to hand_left", { timeout: 30_000 });

    // Reflected in the tree (rotation readout)...
    await expect(
      page.locator('[data-testid="rig-bone-rotation-hand_left"]'),
    ).toContainText("rot 0.600");
    // ...and in the FK viewport (Rust world rotation axis changed).
    await expect
      .poll(
        async () =>
          page
            .locator('[data-testid="rig-bone-axis-hand_left"]')
            .evaluate((el) => ({
              x2: el.getAttribute("x2"),
              y2: el.getAttribute("y2"),
            })),
        { timeout: 30_000 },
      )
      .not.toEqual(axisBefore);
    const rigAfter = await readRig(page);
    expect(
      rigAfter.state?.pose?.overrides?.hand_left?.rotation_rad,
      "Rust document carries the hand_left rotation override",
    ).toBeCloseTo(0.6, 4);
    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);

    // AC1: Volver preserves scene selection and camera framing.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toHaveAttribute("aria-selected", "true");
    const transformAfter = await page
      .locator(".canvas-transform")
      .evaluate((el) => el.getAttribute("style"));
    expect(transformAfter, "camera framing preserved after Volver").toBe(
      transformBefore,
    );
  });

  test("AC2: GUI matches rig.create/rig.set_bone_rotation/rig.get; Undo restores prior pose; unknown bone does not mutate", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t758-cli-"));
    const bridgeDir = fs.mkdtempSync(path.join(os.tmpdir(), "t758-bridge-"));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page, "menu-item-rig-studio");
    await createBiped180(page);
    const afterCreate = await readRig(page);
    expect(afterCreate.revision).toBeTruthy();
    expect(afterCreate.state?.skeleton?.bones?.length).toBe(17);

    // rig.create (CLI/SDK path) on the same biped 180 template (seed 42,
    // same RigService op and default as the GUI bridge) yields the same
    // rig revision as the GUI creation.
    cliCreateProject(cliDir);
    const created = cliOk([
      "rig-create",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--slug",
      "biped",
      "--size",
      "180",
      "--expected-revision",
      "",
    ]);
    expect(
      created.rig_revision,
      "rig.create revision equals the GUI biped 180 creation revision",
    ).toBe(afterCreate.revision);

    // Rotate hand_left through the GUI and compare with
    // rig.set_bone_rotation on the same template.
    await page.locator('[data-testid="rig-bone-hand_left"]').click();
    await page.locator('[data-testid="rig-rotation-input"]').fill("0.5");
    await page.locator('[data-testid="rig-rotation-apply"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Rotation applied to hand_left", { timeout: 30_000 });
    const afterRotate = await readRig(page);
    expect(afterRotate.revision).not.toBe(afterCreate.revision);
    const cliRotate = cliOk([
      "rig-set-bone-rotation",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--bone",
      "hand_left",
      "--rotation-rad",
      "0.5",
      "--expected-revision",
      afterCreate.revision!,
    ]);
    expect(
      cliRotate.rig_revision,
      "rig.set_bone_rotation revision equals the GUI hand_left rotation revision",
    ).toBe(afterRotate.revision);

    // rig.get (CLI) vs the GUI over the same document: persist the GUI
    // snapshot into a fresh project and read it back through Rust.
    await page.locator('[data-testid="rig-save"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Saved scene", { timeout: 30_000 });
    const snap = await sceneSnapshot(page);
    expect(snap?.rig_studio, "saved snapshot carries rig_studio").toBeTruthy();
    cliCreateProject(bridgeDir);
    fs.writeFileSync(
      path.join(bridgeDir, SCENE_REL),
      JSON.stringify(snap, null, 2) + "\n",
    );
    const got = cliOk([
      "rig-get",
      "--project-dir",
      bridgeDir,
      "--path",
      SCENE_REL,
    ]);
    expect(got.rig.rig_revision, "rig.get sees the GUI document revision").toBe(
      afterRotate.revision,
    );
    expect(got.rig.bone_count, "rig.get bone_count on the GUI document").toBe(
      17,
    );
    expect(got.rig.active_skin).toBe(afterRotate.state.active_skin);
    expect(got.rig.definition_ids).toEqual(
      (afterRotate.state.definitions ?? []).map((d: any) => d.id),
    );
    expect(got.rig.instance_ids).toEqual(
      (afterRotate.state.instances ?? []).map((i: any) => i.id),
    );

    // GUI Undo restores the pose before the rotation.
    await page.locator('[data-testid="rig-undo"]').click();
    await expect
      .poll(async () => (await readRig(page)).revision, { timeout: 30_000 })
      .toBe(afterCreate.revision);
    const afterUndo = await readRig(page);
    expect(
      afterUndo.state?.pose?.overrides?.hand_left?.rotation_rad,
      "Undo removed the hand_left rotation override",
    ).toBeUndefined();
    await expect(
      page.locator('[data-testid="rig-bone-rotation-hand_left"]'),
    ).toContainText("rot 0.000");

    // Unknown bone through the GUI bridge: typed error, no mutation.
    const revBeforeGhost = afterUndo.revision;
    const ghostGui = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.rig_studio_set_rotation(
        "no_such_bone",
        0.4,
        0,
        null,
        true,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(ghostGui.ok).toBe(false);
    expect(ghostGui.error?.code).toBe("invalid_input");
    expect((await readRig(page)).revision).toBe(revBeforeGhost);

    // Unknown bone through the CLI on the bridged GUI document: typed
    // error and rig.get revision unchanged.
    const ghostCli = cliErr([
      "rig-set-bone-rotation",
      "--project-dir",
      bridgeDir,
      "--path",
      SCENE_REL,
      "--bone",
      "no_such_bone",
      "--rotation-rad",
      "0.4",
      "--expected-revision",
      afterRotate.revision!,
    ]);
    expect(ghostCli.error?.code).toBe("invalid_input");
    const gotAfterGhost = cliOk([
      "rig-get",
      "--project-dir",
      bridgeDir,
      "--path",
      SCENE_REL,
    ]);
    expect(
      gotAfterGhost.rig.rig_revision,
      "unknown-bone rejection did not mutate the document",
    ).toBe(afterRotate.revision);
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });

  test("AC3: menu+keyboard entry, canceled dirty draft keeps session and focus", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);

    // Keyboard entry (Ctrl+Shift+G advertised by Tools menu/cheat sheet).
    await page.keyboard.press("Control+Shift+G");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "rig",
      { timeout: 30_000 },
    );
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe("studio-title");

    // Escape leaves a clean studio and returns focus to the Scene tab.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect
      .poll(() => activeTestId(page), { timeout: 10_000 })
      .toBe("task27-doc-tab-scene");

    // Menu entry.
    await openStudioFromMenu(page, "menu-item-rig-studio");
    await createBiped180(page);
    await page.locator('[data-testid="rig-bone-hand_left"]').click();
    await page.locator('[data-testid="rig-rotation-input"]').fill("0.75");
    await expect(
      page.locator('[data-testid="studio-draft-dirty"]'),
    ).toBeVisible();

    // Leave with an unapplied draft: confirm opens; Cancel keeps session+foco.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible({
      timeout: 10_000,
    });
    await page.locator('[data-testid="confirm-dialog-cancel-btn"]').click();
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    await expect(
      page.locator('[data-testid="rig-rotation-input"]'),
    ).toHaveValue("0.75");
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("hand_left");
    const focusInsideAfterCancel = await page.evaluate(() => {
      const studio = document.querySelector('[data-testid="studio-window"]');
      return !!studio && studio.contains(document.activeElement);
    });
    expect(
      focusInsideAfterCancel,
      "Cancel restores focus inside the studio session",
    ).toBe(true);

    // Escape with a dirty draft also opens the guard; Escape cancels it and
    // keeps the session, restoring focus again.
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="confirm-dialog"]')).toBeVisible();
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="confirm-dialog"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible();
    const focusInsideAfterEscapeCancel = await page.evaluate(() => {
      const studio = document.querySelector('[data-testid="studio-window"]');
      return !!studio && studio.contains(document.activeElement);
    });
    expect(focusInsideAfterEscapeCancel).toBe(true);

    // Discard and leave through the confirm dialog closes the studio.
    await page.locator('[data-testid="studio-back"]').click();
    await page.locator('[data-testid="confirm-dialog-confirm-btn"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });

  test("AC3: 1280x720 and 1500x960 full-window layout never overlays the scene editor", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page, "menu-item-rig-studio");
    await createBiped180(page);
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);

    for (const viewport of [
      { width: 1280, height: 720 },
      { width: 1500, height: 960 },
    ]) {
      await page.setViewportSize(viewport);
      await openStudioFromMenu(page, "menu-item-rig-studio");
      const label = `${viewport.width}x${viewport.height}`;
      const windowBox = await page
        .locator('[data-testid="studio-window"]')
        .boundingBox();
      expect(windowBox, `${label}: studio window box`).not.toBeNull();
      expect({
        x: Math.round(windowBox!.x),
        y: Math.round(windowBox!.y),
        width: Math.round(windowBox!.width),
        height: Math.round(windowBox!.height),
      }).toEqual({ x: 0, y: 0, ...viewport });

      // The scene editor is hidden (not merely covered): no overlap.
      await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
      const shellDisplay = await page
        .locator('[data-testid="editor-shell"]')
        .evaluate((el) => getComputedStyle(el).display);
      expect(shellDisplay, `${label}: scene shell hidden`).toBe("none");

      // Tree, FK viewport and inspector sit side by side with no overlap.
      const tree = await page
        .locator('[data-testid="rig-tree-pane"]')
        .boundingBox();
      const view = await page
        .locator('[data-testid="rig-viewport-pane"]')
        .boundingBox();
      const insp = await page
        .locator('[data-testid="rig-inspector"]')
        .boundingBox();
      expect(tree && view && insp, `${label}: three panes drawn`).toBeTruthy();
      expect(
        tree!.x + tree!.width,
        `${label}: tree left of viewport`,
      ).toBeLessThanOrEqual(view!.x + 1);
      expect(
        view!.x + view!.width,
        `${label}: viewport left of inspector`,
      ).toBeLessThanOrEqual(insp!.x + 1);
      for (const [name, box] of [
        ["tree", tree!],
        ["viewport", view!],
        ["inspector", insp!],
      ] as const) {
        expect(
          box.x,
          `${label}: ${name} inside viewport`,
        ).toBeGreaterThanOrEqual(0);
        expect(
          box.x + box.width,
          `${label}: ${name} right edge inside window`,
        ).toBeLessThanOrEqual(viewport.width + 1);
        expect(
          box.y + box.height,
          `${label}: ${name} bottom inside window`,
        ).toBeLessThanOrEqual(viewport.height + 1);
      }
      const noHorizontalOverflow = await page
        .locator('[data-testid="studio-window"]')
        .evaluate((el) => el.scrollWidth <= el.clientWidth + 1);
      expect(
        noHorizontalOverflow,
        `${label}: studio window has no horizontal overflow`,
      ).toBe(true);

      await page.locator('[data-testid="studio-back"]').click();
      await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(
        0,
      );
      await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    }
  });

  test("AC4: shared route hosts Atlas in the same session without duplicating modes", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootEditor(page);
    await loadCustomScene(page);

    const tabsBefore = await page
      .locator('[data-testid^="task27-doc-tab-"]')
      .count();
    const modeBefore = await page.evaluate(() =>
      (window as any).__editorTest__.getEditorMode(),
    );
    expect(modeBefore).toBe("scene");

    // First destination: Rig studio through the shared window.
    await openStudioFromMenu(page, "menu-item-rig-studio");
    await expect(
      page.locator('[data-testid="rig-studio-panel"]'),
    ).toBeVisible();
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);

    // Second destination in the same session: existing Atlas studio.
    await openStudioFromMenu(page, "menu-item-atlas-studio");
    await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
      "data-studio",
      "atlas",
    );
    await expect(
      page.locator('[data-testid="atlas-studio-panel"]'),
    ).toBeVisible();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();

    // Real Atlas work through the Rust bridge inside the shared window.
    await page.locator('[data-testid="atlas-add-id"]').fill("hero");
    await page.locator('[data-testid="atlas-add-w"]').fill("32");
    await page.locator('[data-testid="atlas-add-h"]').fill("24");
    await page.locator('[data-testid="atlas-add-button"]').click();
    await page.locator('[data-testid="atlas-repack"]').click();
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toBeVisible({
      timeout: 30_000,
    });
    const atlas = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.get_atlas_studio();
      const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
      return parsed?.state ?? null;
    });
    expect(atlas?.plan?.frames?.length, "Atlas plan built in Rust").toBe(1);

    // Shared route returns to the same Scene session, no new mode/tab.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toHaveCount(0);
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible();
    const tabsAfter = await page
      .locator('[data-testid^="task27-doc-tab-"]')
      .count();
    const modeAfter = await page.evaluate(() =>
      (window as any).__editorTest__.getEditorMode(),
    );
    expect(modeAfter, "studios do not add editor modes").toBe("scene");
    expect(tabsAfter, "studios do not add document tabs").toBe(tabsBefore);
    await expect(
      page.locator('[data-testid="hierarchy-entity-rig-target"]'),
    ).toBeVisible();
    expect(pageErrors, "no page errors in the AC4 journey").toEqual([]);
  });
});
