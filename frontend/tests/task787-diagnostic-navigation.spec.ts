/**
 * TASK-787 — saltar de un diagnóstico al recurso y verificar la corrección.
 *
 * Real evidence over the Rust/WASM engine (own vite port via
 * playwright.task787.config.ts; the shared :5173 dev server is never
 * touched):
 * - AC1: in the Validation Center, a missing texture
 *   (`sprite_image_not_found`) opens its holder entity by reference
 *   (Inspector Sprite2D asset field shows the ghost asset) and a
 *   broken motion bond (`dangling_reference`, clip track → missing
 *   bone, from the Rust doctor) opens the Rig Studio; after coming
 *   back, reopening the center reselects the SAME diagnostic.
 * - AC2: the doctor issue the view shows carries the same code,
 *   resource, revision and cause the agentic `editor-doctor-cli
 *   check` reports for the same document (asserted in Rust focal
 *   tests; here the bridge payload fields are read back from the
 *   exact payload the view renders). Fixing only the motion bond
 *   and revalidating retires exactly that warning; the texture
 *   warning remains.
 * - AC3: after the bond is fixed, reopening the center does NOT
 *   resurrect the retired doctor alert from the focus recorded
 *   when navigating to it; an issue with no resolvable resource
 *   keeps a copiable diagnostic and offers no navigation.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const GHOST_ASSET = "ghost787.png";
const GHOST_BONE = "ghost_bone_787";
const DOCTOR_ROW = `[data-testid^="vc-issue-doctor-dangling_reference-clip:walk_787"]`;
const SPRITE_ROW = `[data-testid="vc-issue-sprite-image-${GHOST_ASSET}"]`;

async function bootEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1&skip-onboarding=1");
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
      typeof (window as any).__editorTest__?.get_scene_snapshot === "function" &&
      typeof (window as any).__editorTest__?.get_validation_issues_wasm ===
        "function" &&
      typeof (window as any).__editorTest__?.get_sprite_image_diagnostics ===
        "function" &&
      typeof (window as any).__openValidationCenter === "function" &&
      typeof (window as any).__registerSchemaIssue === "function",
    undefined,
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.context().grantPermissions(
    ["clipboard-read", "clipboard-write"],
    { origin: new URL(page.url()).origin },
  );
}

async function sceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

async function loadScene(page: Page, scene: unknown): Promise<void> {
  await page.evaluate((json) => {
    (window as any).__editorTest__.load_scene_json(json);
  }, JSON.stringify(scene));
}

/** Canonical clip list of the selected rig instance inside a snapshot.
 *  An instance without clips serializes without the key (serde skip),
 *  so the array is created on the snapshot when absent. */
function canonicalClips(snap: any): any[] {
  const rig = snap.rig_studio;
  if (rig?.instances?.[0] && typeof rig.instances[0] === "object") {
    rig.instances[0].clips ??= [];
    return rig.instances[0].clips;
  }
  if (
    rig?.definitions?.[0]?.instances?.[0] &&
    typeof rig.definitions[0].instances[0] === "object"
  ) {
    const inst = rig.definitions[0].instances[0];
    inst.clips ??= [];
    return inst.clips;
  }
  if (Array.isArray(rig?.clips)) return rig.clips;
  if (rig && typeof rig === "object") {
    rig.clips = [];
    return rig.clips;
  }
  throw new Error("no canonical clips array in rig snapshot");
}

function firstBoneId(snap: any): string {
  const rig = snap.rig_studio;
  const id =
    rig?.definitions?.[0]?.skeleton?.bones?.[0]?.id ??
    rig?.skeleton?.bones?.[0]?.id;
  if (!id) throw new Error("no skeleton bone in rig snapshot");
  return id;
}

const GHOST_TRACK = {
  bone: GHOST_BONE,
  rotation: [{ time_ms: 0, rotation_rad: 0 }],
  translation: [],
  scale: [],
};

async function openValidationCenter(page: Page): Promise<void> {
  await page.evaluate(() => (window as any).__openValidationCenter());
  await expect(page.locator('[data-testid="validation-center"]')).toBeVisible({
    timeout: 30_000,
  });
}

async function closeValidationCenter(page: Page): Promise<void> {
  await page.locator('[data-testid="vc-close-btn"]').click();
  await expect(
    page.locator('[data-testid="validation-center"]'),
  ).toBeHidden({ timeout: 15_000 });
}

async function inspectorAssetValue(page: Page): Promise<string> {
  return page.evaluate(() => {
    const el = document.querySelector(
      '[data-testid="sprite-asset-text-input"]',
    ) as HTMLInputElement | null;
    return el?.value ?? "";
  });
}

test.describe("TASK-787 diagnostic navigation", () => {
  test("texture + motion bond: open by reference, return to same diagnostic, fix retires only the bond", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);

    // Base scene + a real rig created through the GUI (TASK-761 pattern).
    await loadScene(page, {
      version: "0.1",
      scene_id: "task787-scene",
      name: "Task787 Scene",
      entities: [
        {
          id: "rig-target",
          name: "Hero787",
          components: [
            { type_id: "editor.Name", values: { name: "Hero787" } },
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
    });
    const toolsMenu = await openMenu(page, "tools");
    await toolsMenu.locator('[data-testid="menu-item-rig-studio"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="rig-template-kind"]').selectOption("biped");
    await page.locator('[data-testid="rig-template-size"]').fill("180");
    await page.locator('[data-testid="rig-create-template"]').click();
    await expect(page.locator('[data-testid="rig-bone-hand_left"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeHidden({
      timeout: 30_000,
    });

    // Forge both defects on the persisted snapshot and reload:
    // a clip track bound to a missing bone (broken motion bond) and
    // a sprite referencing a never-imported texture.
    const snap = await sceneSnapshot(page);
    expect(snap?.rig_studio, "snapshot carries rig_studio").toBeTruthy();
    const realBone = firstBoneId(snap);
    canonicalClips(snap).push({
      name: "walk_787",
      duration_ms: 1000,
      tracks: [GHOST_TRACK],
    });
    snap.entities.push({
      id: "t787-ent",
      name: "Tex787",
      components: [
        { type_id: "editor.Name", values: { name: "Tex787" } },
        {
          type_id: "editor.Transform2D",
          values: {
            translation: { x: 0, y: 0 },
            rotation: 0,
            scale: { x: 1, y: 1 },
          },
        },
        {
          type_id: "editor.Sprite2D",
          values: {
            asset: GHOST_ASSET,
            color: { r: 1, g: 1, b: 1, a: 1 },
            anchor: "Center",
          },
        },
      ],
    });
    await loadScene(page, snap);

    // AC2 (bridge read-back): the doctor issue the view renders
    // carries code/resource/revision/cause from the Rust doctor.
    const doctorIssue = await page
      .waitForFunction(
        () => {
          const raw = (window as any).__editorTest__.get_validation_issues_wasm();
          const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
          return (
            parsed.find((i: any) => i.code === "dangling_reference") ?? null
          );
        },
        undefined,
        { timeout: 60_000 },
      )
      .then((h) => h.jsonValue())
      .catch(() => null);
    expect(doctorIssue, "doctor dangling issue reaches the bridge").toMatchObject({
      code: "dangling_reference",
      resource_ref: `bone:${GHOST_BONE}`,
      holder_ref: "clip:walk_787",
    });
    expect(doctorIssue.revision, "doctor issue revision").toMatch(/^rev-/);
    expect(doctorIssue.cause, "doctor issue cause").toContain(GHOST_BONE);
    const doctorRevision = doctorIssue.revision as string;

    // The sprite diagnostic names the referencing entity.
    await expect
      .poll(
        async () =>
          page.evaluate(async (asset) => {
            const raw =
              await (window as any).__editorTest__.get_sprite_image_diagnostics();
            const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
            return parsed.filter((d: any) => d.asset === asset);
          }, GHOST_ASSET),
        { timeout: 60_000, message: "ghost texture diagnostic recorded" },
      ).toHaveLength(1);
    const spriteDiags: any[] = await page.evaluate(async () => {
      const raw =
        await (window as any).__editorTest__.get_sprite_image_diagnostics();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(spriteDiags[0].entity ?? "", "sprite diagnostic entity").toContain(
      "t787-ent",
    );

    // ── AC1 texture: open by reference, return to same diagnostic ──
    await openValidationCenter(page);
    const spriteRow = page.locator(SPRITE_ROW);
    await expect(spriteRow).toBeVisible({ timeout: 30_000 });
    await spriteRow.click();
    const detail = page.locator('[data-testid="vc-detail"]');
    await expect(detail).toContainText("sprite_image_not_found");
    await expect(detail).toContainText(GHOST_ASSET);
    await page.locator('[data-testid="vc-detail-navigate"]').click();
    await expect
      .poll(async () => inspectorAssetValue(page), {
        timeout: 30_000,
        message: "Inspector shows the ghost asset of the opened entity",
      })
      .toBe(GHOST_ASSET);

    await closeValidationCenter(page);
    await openValidationCenter(page);
    await expect(page.locator(SPRITE_ROW)).toHaveClass(/vc-issue--selected/, {
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="vc-detail"]')).toContainText(
      "sprite_image_not_found",
    );

    // ── AC1 motion bond: open Rig Studio by reference, copy, return ──
    const doctorRow = page.locator(DOCTOR_ROW);
    await expect(doctorRow).toBeVisible({ timeout: 30_000 });
    await doctorRow.click();
    await expect(page.locator('[data-testid="vc-detail-resource"]')).toHaveText(
      `bone:${GHOST_BONE}`,
    );
    await expect(page.locator('[data-testid="vc-detail-revision"]')).toHaveText(
      doctorRevision,
    );
    await expect(page.locator('[data-testid="vc-detail-cause"]')).toContainText(
      GHOST_BONE,
    );
    await page.locator('[data-testid="vc-detail-copy"]').click();
    await expect(page.locator('[data-testid="vc-detail-copy"]')).toHaveText(
      "Copied",
    );
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    expect(copied).toContain("code: dangling_reference");
    expect(copied).toContain(`resource: bone:${GHOST_BONE}`);
    expect(copied).toContain(`revision: ${doctorRevision}`);

    await page.locator('[data-testid="vc-detail-navigate"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
      timeout: 30_000,
    });
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeHidden({
      timeout: 30_000,
    });

    await closeValidationCenter(page);
    await openValidationCenter(page);
    await expect(page.locator(DOCTOR_ROW)).toHaveClass(/vc-issue--selected/, {
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="vc-detail-resource"]')).toHaveText(
      `bone:${GHOST_BONE}`,
    );

    // ── AC2 scoped fix + AC3 no resurrection ──
    // Fix ONLY the motion bond; close the center (focus to the
    // doctor issue is still recorded from navigation), reload,
    // reopen: the retired alert must not come back, the texture
    // warning must remain.
    await closeValidationCenter(page);
    const snap2 = await sceneSnapshot(page);
    const clips = canonicalClips(snap2);
    const clip = clips.find((c: any) => c.name === "walk_787");
    expect(clip, "ghost clip present before fix").toBeTruthy();
    clip.tracks[0].bone = realBone;
    await loadScene(page, snap2);

    // Make sure the engine re-diagnosed the fixed document.
    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const raw =
              (window as any).__editorTest__.get_validation_issues_wasm();
            const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
            return parsed.filter(
              (i: any) => i.code === "dangling_reference",
            ).length;
          }),
        { timeout: 60_000, message: "fixed bond leaves the bridge poll" },
      )
      .toBe(0);

    await openValidationCenter(page);
    await expect(page.locator(DOCTOR_ROW)).toHaveCount(0, { timeout: 30_000 });
    await expect(page.locator('[data-testid="vc-detail"]')).not.toContainText(
      "dangling_reference",
    );
    await expect(page.locator(SPRITE_ROW)).toBeVisible({ timeout: 30_000 });

    // A further explicit revalidation keeps the retirement.
    await page.locator('[data-testid="vc-refresh-btn"]').click();
    await page.waitForTimeout(1500);
    await expect(page.locator(DOCTOR_ROW)).toHaveCount(0);
    await expect(page.locator(SPRITE_ROW)).toBeVisible();

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });

  test("unresolvable issue: copiable diagnostic, no navigation offered", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadScene(page, {
      version: "0.1",
      scene_id: "t787b-scene",
      name: "t787b-scene",
      entities: [
        {
          id: "t787b-ent",
          name: "B787",
          components: [
            { type_id: "editor.Name", values: { name: "B787" } },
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
    });

    // Seed a one-shot registry issue with NO reference at all, let
    // ProblemsTab drain it, and open its Validation Center detail
    // through the link (TASK-343 snapshot path).
    await page.evaluate(() => {
      (window as any).__registerSchemaIssue({
        severity: "error",
        category: "schema",
        domain: "code",
        code: "task787_unresolvable",
        message: "TASK-787 unresolvable diagnostic without a resource",
      });
    });
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    const panel = page.locator('[data-testid="bottom-tabpanel-problems"]');
    await expect(page.locator('[data-testid="bottom-dock-tab-console"]')).toBeVisible();
    await page.locator('[data-testid="bottom-dock-tab-problems"]').click();
    await expect(panel).toContainText("task787_unresolvable", {
      timeout: 30_000,
    });
    await panel
      .locator(`button[data-testid^="problems-issue-"]`, {
        hasText: "TASK-787 unresolvable diagnostic without a resource",
      })
      .click();

    const detail = page.locator('[data-testid="vc-detail"]');
    await expect(detail).toBeVisible({ timeout: 30_000 });
    await expect(detail).toContainText(
      "TASK-787 unresolvable diagnostic without a resource",
    );
    // AC3: no resolvable resource → no navigation button at all…
    await expect(page.locator('[data-testid="vc-detail-navigate"]')).toHaveCount(
      0,
    );
    // …but the diagnostic is copiable and complete.
    await page.locator('[data-testid="vc-detail-copy"]').click();
    await expect(page.locator('[data-testid="vc-detail-copy"]')).toHaveText(
      "Copied",
    );
    const copied = await page.evaluate(() => navigator.clipboard.readText());
    expect(copied).toContain("code: task787_unresolvable");
    expect(copied).toContain("TASK-787 unresolvable diagnostic");

    expect(pageErrors, `page errors: ${pageErrors.join(" | ")}`).toEqual([]);
  });
});
