/**
 * TASK-760 — editar IK y pesos con el ámbito del rig siempre visible.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task760.config.ts):
 * - AC1: with two instances of one definition, the always-visible
 *   scope banner shows the selected instance identifier, its
 *   definition, the IK effector, the active skin and the selected
 *   vertex influences; switching instances updates every readout
 *   (banner + reseeded IK inputs) and the inspector headings
 *   distinguish local controls (pose/IK/skin selection) from the
 *   definition-shared skin weights.
 * - AC2: rig.set_ik_target / rig.set_vertex_weight /
 *   rig.set_active_skin through the GUI are contrasted with the
 *   CLI ops and rig.get over the same template (equal rig
 *   revisions); an invalid weight (negative) is rejected on both
 *   surfaces and preserves the revision. Note: the biped template
 *   ships a single skin, so the skin parity step selects that
 *   skin on both surfaces and compares the readback revision.
 * - AC3: rig.set_instance_bone_rotation on instance A leaves B
 *   intact in the persisted document; Save + rig.get preserve the
 *   separation, and GUI Undo reverts only that rotation (the
 *   instance's diverged IK target survives the undo).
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
  scene_id: "task760-scene",
  name: "Task760 Scene",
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

async function openStudioFromMenu(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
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

function instanceById(state: any, id: string): any {
  return (state.instances ?? []).find((i: any) => i.id === id);
}

function instanceIkTarget(state: any, id: string): { x: number; y: number } {
  return instanceById(state, id)?.ik_goals?.[0]?.target;
}

function instanceBoneRotation(state: any, id: string, bone: string) {
  return instanceById(state, id)?.pose?.overrides?.[bone]?.rotation_rad;
}

async function sceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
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
    "task760",
    "--name",
    "Task760",
  ]);
}

function cliRigGet(dir: string): any {
  return cliOk(["rig-get", "--project-dir", dir, "--path", SCENE_REL]);
}

test.describe("TASK-760 rig scope always visible", () => {
  test("AC1+AC3: switching instances updates scope banner, IK inputs and pose; instance rotation isolates B, save preserves and undo reverts only that edit", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const bridgeDir = fs.mkdtempSync(path.join(os.tmpdir(), "t760-bridge-"));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page);
    await createBiped180(page);

    const created = await readRig(page);
    const defaultInstance = created.state.instances[0].id as string;
    const definitionId = created.state.definitions[0].id as string;
    const restIk = created.state.ik_goals[0].target as { x: number; y: number };

    // AC1: the scope banner is visible from the start and names
    // instance, shared definition, effector, active skin and the
    // selected vertex (0) influences from Rust state.
    await expect(page.locator('[data-testid="rig-scope"]')).toBeVisible();
    await expect(
      page.locator('[data-testid="rig-scope-instance"]'),
    ).toContainText(`Instance (local): ${defaultInstance}`);
    await expect(
      page.locator('[data-testid="rig-scope-definition"]'),
    ).toContainText(`Definition (shared): ${definitionId}`);
    await expect(
      page.locator('[data-testid="rig-scope-effector"]'),
    ).toContainText("Effector: hand_left");
    await expect(page.locator('[data-testid="rig-scope-skin"]')).toContainText(
      "Active skin (local): skin_default",
    );
    await expect(
      page.locator('[data-testid="rig-scope-vertex"]'),
    ).toContainText("Vertex 0 influences (definition):");
    await expect(
      page.locator('[data-testid="rig-scope-vertex"]'),
    ).toContainText("pelvis=");
    // Local vs definition controls are labelled in the inspector.
    await expect(page.locator('[data-testid="rig-inspector"]')).toContainText(
      "IK goal (local to selected instance)",
    );
    await expect(page.locator('[data-testid="rig-inspector"]')).toContainText(
      "Skin weights (definition — shared by all instances)",
    );

    // Add hero_b: the service auto-selects it; the banner follows.
    await page.locator('[data-testid="rig-instance-new-id"]').fill("hero_b");
    await page.locator('[data-testid="rig-instance-add"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText('Instance "hero_b" added', { timeout: 30_000 });
    await expect(
      page.locator('[data-testid="rig-scope-instance"]'),
    ).toContainText("Instance (local): hero_b");
    await expect(
      page.locator('[data-testid="rig-scope-definition"]'),
    ).toContainText(`Definition (shared): ${definitionId}`);
    await expect(
      page.locator('[data-testid="rig-scope-effector"]'),
    ).toContainText("Effector: hand_left");

    // Diverge hero_b's IK target through the inspector (local op).
    const heroIk = { x: restIk.x + 30, y: restIk.y - 20 };
    await page.locator('[data-testid="rig-ik-x"]').fill(String(heroIk.x));
    await page.locator('[data-testid="rig-ik-y"]').fill(String(heroIk.y));
    await page.locator('[data-testid="rig-ik-apply"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("IK target applied", { timeout: 30_000 });
    await expect
      .poll(
        async () => instanceIkTarget((await readRig(page)).state, "hero_b")?.x,
        { timeout: 30_000 },
      )
      .toBeCloseTo(heroIk.x, 3);
    let stateNow = (await readRig(page)).state;
    expect(
      instanceIkTarget(stateNow, defaultInstance)?.x,
      "default instance IK target untouched by hero_b edit",
    ).toBeCloseTo(restIk.x, 3);

    // Switch back to the default instance: banner + IK inputs now
    // show the default instance's own goal (reseeded, not stale).
    await page
      .locator(`[data-testid="rig-instance-${defaultInstance}"]`)
      .click();
    await expect(
      page.locator('[data-testid="rig-scope-instance"]'),
    ).toContainText(`Instance (local): ${defaultInstance}`, {
      timeout: 30_000,
    });
    await expect
      .poll(
        async () =>
          Number(await page.locator('[data-testid="rig-ik-x"]').inputValue()),
        { timeout: 30_000 },
      )
      .toBeCloseTo(restIk.x, 3);
    await expect
      .poll(
        async () =>
          Number(await page.locator('[data-testid="rig-ik-y"]').inputValue()),
        { timeout: 30_000 },
      )
      .toBeCloseTo(restIk.y, 3);

    // AC3: rotate forearm_left on hero_b only (single apply).
    await page.locator('[data-testid="rig-instance-hero_b"]').click();
    await expect(
      page.locator('[data-testid="rig-scope-instance"]'),
    ).toContainText("Instance (local): hero_b", { timeout: 30_000 });
    await page.locator('[data-testid="rig-bone-forearm_left"]').click();
    await page
      .locator('[data-testid="rig-instance-rotation-input"]')
      .fill("0.9");
    const revBeforeRotation = (await readRig(page)).revision;
    const applyRotation = page.locator(
      '[data-testid="rig-instance-rotation-apply"]',
    );
    await applyRotation.scrollIntoViewIfNeeded();
    await applyRotation.click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Instance rotation applied", { timeout: 30_000 });
    await expect
      .poll(
        async () =>
          instanceBoneRotation(
            (await readRig(page)).state,
            "hero_b",
            "forearm_left",
          ),
        { timeout: 30_000 },
      )
      .toBeCloseTo(0.9, 4);
    stateNow = (await readRig(page)).state;
    expect(
      instanceBoneRotation(stateNow, defaultInstance, "forearm_left"),
      "default instance B untouched by hero_b rotation",
    ).toBeUndefined();
    const revAfterRotation = (await readRig(page)).revision;
    expect(revAfterRotation).not.toBe(revBeforeRotation);

    // Switching to B shows its rest rotation in tree + banner
    // instance; switching back shows hero_b's rotation readout.
    await page
      .locator(`[data-testid="rig-instance-${defaultInstance}"]`)
      .click();
    await expect(
      page.locator('[data-testid="rig-bone-rotation-forearm_left"]'),
    ).toContainText("rot 0.000", { timeout: 30_000 });
    await page.locator('[data-testid="rig-instance-hero_b"]').click();
    await expect(
      page.locator('[data-testid="rig-instance-rotation-current"]'),
    ).toContainText("0.900", { timeout: 30_000 });

    // Save: rig.get over the saved snapshot preserves the
    // separation (both instances, edited revision).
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
    const got = cliRigGet(bridgeDir);
    expect(got.rig.rig_revision).toBe(revAfterRotation);
    expect(got.rig.instance_ids).toEqual(
      expect.arrayContaining([defaultInstance, "hero_b"]),
    );
    expect(got.rig.definition_ids).toEqual([definitionId]);
    expect(got.rig.active_skin).toBe("skin_default");

    // Undo reverts one edit at a time: selection switches are
    // undoable ops too, so the first two undos only revert the
    // re-selections made after the rotation, and the third
    // reverts the rotation edit itself. The diverged IK target
    // survives all three; B stays at rest throughout.
    await page.locator('[data-testid="rig-undo"]').click();
    await expect
      .poll(async () => (await readRig(page)).state.selected_instance, {
        timeout: 30_000,
      })
      .toBe(defaultInstance);
    await expect
      .poll(
        async () =>
          instanceBoneRotation(
            (await readRig(page)).state,
            "hero_b",
            "forearm_left",
          ),
        { timeout: 30_000 },
      )
      .toBeCloseTo(0.9, 4);
    // Second undo reverts only the switch back to the default
    // instance: hero_b selected again, rotation still present.
    await page.locator('[data-testid="rig-undo"]').click();
    await expect
      .poll(async () => (await readRig(page)).state.selected_instance, {
        timeout: 30_000,
      })
      .toBe("hero_b");
    // Third undo reverts the rotation edit itself, landing
    // exactly on the pre-rotation revision.
    await page.locator('[data-testid="rig-undo"]').click();
    await expect
      .poll(async () => (await readRig(page)).revision, { timeout: 30_000 })
      .toBe(revBeforeRotation);
    const undone = (await readRig(page)).state;
    expect(
      instanceBoneRotation(undone, "hero_b", "forearm_left"),
      "undo removed hero_b rotation edit (back to the IK-solve residue ~0)",
    ).toBeCloseTo(0, 4);
    expect(
      instanceBoneRotation(undone, defaultInstance, "forearm_left"),
      "default instance still at rest after undo",
    ).toBeUndefined();
    expect(
      instanceIkTarget(undone, "hero_b")?.x,
      "undo kept hero_b IK target (only the rotation reverted)",
    ).toBeCloseTo(heroIk.x, 3);
    expect(pageErrors, "no page errors in the AC1/AC3 journey").toEqual([]);
  });

  test("AC2: GUI rig.set_ik_target/set_vertex_weight/set_active_skin match CLI ops and rig.get; invalid weight preserves state", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const cliDir = fs.mkdtempSync(path.join(os.tmpdir(), "t760-cli-"));
    const bridgeDir = fs.mkdtempSync(path.join(os.tmpdir(), "t760-bridge2-"));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page);
    await createBiped180(page);
    const afterCreate = await readRig(page);
    expect(afterCreate.revision).toBeTruthy();
    const restTarget = afterCreate.state.ik_goals[0].target as {
      x: number;
      y: number;
    };
    const dominant = (
      afterCreate.state.skinned_mesh.weights[0].influences as Array<{
        bone: string;
        weight: number;
      }>
    ).reduce((best, inf) => (inf.weight > best.weight ? inf : best))
      .bone as string;

    // Same starting revision on both surfaces (seed 42 template).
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
    expect(created.rig_revision).toBe(afterCreate.revision);

    // rig.set_ik_target: GUI inspector vs CLI, equal revisions.
    const ikX = restTarget.x + 10;
    const ikY = restTarget.y - 10;
    await page.locator('[data-testid="rig-ik-x"]').fill(String(ikX));
    await page.locator('[data-testid="rig-ik-y"]').fill(String(ikY));
    await page.locator('[data-testid="rig-ik-apply"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("IK target applied", { timeout: 30_000 });
    const afterIk = await readRig(page);
    const cliIk = cliOk([
      "rig-set-ik-target",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--x",
      String(ikX),
      "--y",
      String(ikY),
      "--expected-revision",
      afterCreate.revision!,
    ]);
    expect(cliIk.rig_revision).toBe(afterIk.revision);

    // rig.set_vertex_weight: GUI weight controls vs CLI.
    await page.locator(`[data-testid="rig-bone-${dominant}"]`).click();
    await page.locator('[data-testid="rig-weight-vertex"]').fill("0");
    await page.locator('[data-testid="rig-weight-value"]').fill("3");
    await page.locator('[data-testid="rig-weight-apply"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Weight applied", { timeout: 30_000 });
    const afterWeight = await readRig(page);
    const cliWeight = cliOk([
      "rig-set-vertex-weight",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--vertex",
      "0",
      "--bone",
      dominant,
      "--weight",
      "3",
      "--expected-revision",
      afterIk.revision!,
    ]);
    expect(cliWeight.rig_revision).toBe(afterWeight.revision);
    const influences = afterWeight.state.skinned_mesh.weights[0]
      .influences as Array<{
      bone: string;
      weight: number;
    }>;
    const sum = influences.reduce((acc, i) => acc + i.weight, 0);
    expect(sum).toBeCloseTo(1, 3);
    await expect(
      page.locator('[data-testid="rig-weight-influences"]'),
    ).toContainText(`${dominant}:`);

    // rig.set_active_skin: bridge vs CLI (single-skin template:
    // both select skin_default; readback revisions must match).
    const skinGui = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.rig_studio_set_active_skin(
        "skin_default",
        null,
        true,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(skinGui.ok).toBe(true);
    const afterSkin = await readRig(page);
    const cliSkin = cliOk([
      "rig-set-active-skin",
      "--project-dir",
      cliDir,
      "--path",
      SCENE_REL,
      "--skin",
      "skin_default",
      "--expected-revision",
      afterWeight.revision!,
    ]);
    expect(cliSkin.rig_revision).toBe(afterSkin.revision);
    expect(afterSkin.state.active_skin).toBe("skin_default");

    // rig.get over the saved GUI snapshot sees the same revision,
    // skin and identity lists as the GUI document.
    await page.locator('[data-testid="rig-save"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText("Saved scene", { timeout: 30_000 });
    const snap = await sceneSnapshot(page);
    cliCreateProject(bridgeDir);
    fs.writeFileSync(
      path.join(bridgeDir, SCENE_REL),
      JSON.stringify(snap, null, 2) + "\n",
    );
    const got = cliRigGet(bridgeDir);
    expect(got.rig.rig_revision).toBe(afterSkin.revision);
    expect(got.rig.active_skin).toBe("skin_default");
    expect(got.rig.bone_count).toBe(17);

    // Invalid weight (negative) on the GUI bridge: typed error,
    // revision preserved.
    const revBeforeInvalid = afterSkin.revision;
    const badGui = await page.evaluate((bone: string) => {
      const raw = (window as any).__editorTest__.rig_studio_set_vertex_weight(
        0,
        bone,
        -1,
        null,
        true,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, dominant);
    expect(badGui.ok).toBe(false);
    expect(badGui.error?.code).toBe("invalid_input");
    expect((await readRig(page)).revision).toBe(revBeforeInvalid);

    // Invalid weight via CLI on the bridged document: typed error
    // and rig.get revision unchanged.
    const badCli = cliErr([
      "rig-set-vertex-weight",
      "--project-dir",
      bridgeDir,
      "--path",
      SCENE_REL,
      "--vertex",
      "0",
      "--bone",
      dominant,
      // Equals form: a space-separated -1 is parsed as a flag by
      // clap and never reaches the rig service.
      "--weight=-1",
      "--expected-revision",
      revBeforeInvalid!,
    ]);
    expect(badCli.error?.code).toBe("invalid_input");
    expect(cliRigGet(bridgeDir).rig.rig_revision).toBe(revBeforeInvalid);
    expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
  });
});
