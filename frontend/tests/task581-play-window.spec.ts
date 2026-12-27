/**
 * TASK-581 (PG-08 R16) — open the game in a native window from
 * the GUI with explicit delivery to the local host.
 *
 * The page cannot launch `play-window` (no host channel exists:
 * serve-bundle is static-only), so the honest contract pinned
 * here is:
 *  - Integrated Play still works (banner enter/exit restored).
 *  - Run → "Play in Native Window — Current Scene" / "— Project
 *    from Start" opens a consent dialog on this origin; with
 *    unsaved edits Confirm stays disabled until the user picks
 *    Save-first or Temporary snapshot (keyboard-operable radios).
 *  - Escape cancels with zero effects: snapshot OPFS hashes,
 *    the dirty dot, the hierarchy and the scene revision token
 *    are exactly as before.
 *  - Snapshot confirm downloads ONE package; the dialog shows
 *    the package SHA-256 (verified here against the downloaded
 *    bytes) and the exact terminal command. The snapshot scene
 *    inside the zip carries the dirty edit (2 entities) while
 *    OPFS keeps the saved bytes (1 entity) — package-only
 *    overlay, draft/history untouched.
 *  - Save-first (keyboard) persists via the existing save flow
 *    and packages the `saved-after-save` revision (OPFS scene
 *    then holds both entities; dirty dot cleared by the save).
 *  - Project-from-start targets the scene `project.json`
 *    `active_scene` resolves to (expectation derived from the
 *    extracted package, independently of the dialog text).
 *  - A second origin (53182) boots empty: changing port does
 *    not carry OPFS over, and its dialog names its own origin.
 *
 * GUI seeding uses the real product path (scene prompt, add
 * entity, Ctrl+S) — the same route as task523. The native
 * window itself is NOT_RUN here (no display; the package +
 * command are the deliverable, verified byte-exact).
 *
 * Config: playwright.task581.config.ts (ports 53181/53182).
 * Screenshot: $TMPDIR/task581-play-window.png
 */
import { expect, Page, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { join } from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const ORIGIN_A = "http://localhost:53181";
const ORIGIN_B = "http://localhost:53182";
const WASM_LOAD_TIMEOUT = 120_000;
const SCENE_A = "PW581A";
const SCENE_B = "PW581B";
const OUT_DIR = join(process.env.TMPDIR ?? "/tmp", "task581");
const ZIP_A = join(OUT_DIR, "current-scene.zip");
const ZIP_START = join(OUT_DIR, "project-start.zip");
const ZIP_SAVE = join(OUT_DIR, "save-first.zip");
const SCREENSHOT_PATH = join(OUT_DIR, "task581-play-window.png");

// ── GUI helpers (mirrors task523-project-backup.spec.ts) ────────────

async function tabCount(page: Page): Promise<number> {
  return page
    .locator('[data-testid="scene-tabs"] .scene-tab:not(.scene-tab-new-btn)')
    .count();
}

async function hierarchyCount(page: Page): Promise<number> {
  return page.locator('[data-testid^="hierarchy-entity-"]').count();
}

async function expectHierarchy(page: Page, n: number): Promise<void> {
  await expect
    .poll(async () => hierarchyCount(page), { timeout: 20_000 })
    .toBe(n);
}

function activeDirtyDot(page: Page) {
  return page.locator(
    '[data-testid="scene-tabs"] .scene-tab.active .scene-tab-dirty-dot',
  );
}

async function openFreshEditor(page: Page, origin: string): Promise<void> {
  await page.setViewportSize({ width: 1600, height: 1000 });
  await page.goto(`${origin}/?skip-welcome=1`);
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForTimeout(1000);
  await dismissOnboardingIfVisible(page);
  await expect.poll(async () => tabCount(page), { timeout: 30_000 }).toBe(1);
}

async function createSceneViaPrompt(page: Page, name: string): Promise<void> {
  await page.locator('[data-testid="scene-tab-new-btn"]').click();
  await page.locator('[data-testid="prompt-dialog-input"]').fill(name);
  await page.locator('[data-testid="prompt-dialog-confirm-btn"]').click();
  await expect(page.locator(`[data-testid="scene-tab-${name}"]`)).toBeVisible({
    timeout: 30_000,
  });
}

/** Click a tab; resolve a possible unsaved guard by discarding. */
async function clickTabDiscardingIfGuarded(
  page: Page,
  name: string,
): Promise<void> {
  await page.locator(`[data-testid="scene-tab-${name}"]`).click();
  const dialog = page.locator('[data-testid="unsaved-dialog"]');
  const guarded = await dialog
    .waitFor({ state: "visible", timeout: 4_000 })
    .then(() => true)
    .catch(() => false);
  if (guarded) {
    await page.locator('[data-testid="unsaved-discard-btn"]').click();
  }
  await expect(
    page.locator(`[data-testid="scene-tab-${name}"].active`),
  ).toBeVisible({ timeout: 20_000 });
}

async function addEntity(page: Page): Promise<void> {
  await page.locator('[data-testid="add-entity-btn"]').first().click();
  await page.waitForTimeout(1200);
}

async function saveCurrentScene(page: Page, name: string): Promise<void> {
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    `Saved scene "${name}"`,
    { timeout: 20_000 },
  );
  await expect(activeDirtyDot(page)).toHaveCount(0);
}

/** Create + switch to a scene holding one entity, saved clean. */
async function buildSavedScene(page: Page, name: string): Promise<void> {
  await createSceneViaPrompt(page, name);
  await clickTabDiscardingIfGuarded(page, name);
  await expectHierarchy(page, 0);
  await addEntity(page);
  await expectHierarchy(page, 1);
  await saveCurrentScene(page, name);
}

/** path → sha256 hex for every OPFS project file (523 pattern). */
async function opfsSnapshot(page: Page): Promise<Record<string, string>> {
  return page.evaluate(async () => {
    const w = window as any;
    const tree = await w.opfs_list_tree("");
    const paths: string[] = (tree.ok ? tree.value : []).filter(
      (p: string) => p !== "dock-prefs.json",
    );
    const out: Record<string, string> = {};
    for (const path of paths) {
      const loaded = await w.opfs_load_binary(path);
      const bytes: Uint8Array = loaded.ok ? loaded.value : new Uint8Array();
      const digest = await crypto.subtle.digest("SHA-256", bytes);
      out[path] = [...new Uint8Array(digest)]
        .map((b) => b.toString(16).padStart(2, "0"))
        .join("");
    }
    return out;
  });
}

async function sceneRevisionToken(page: Page): Promise<string | null> {
  return page.evaluate(async () => {
    const w = window as any;
    const fn = w.__editorTest__?.get_scene_revision;
    if (typeof fn !== "function") return null;
    const raw = await fn();
    return typeof raw === "string" && raw.length > 0 ? raw : null;
  });
}

async function openRunMenuItem(page: Page, testId: string): Promise<void> {
  const trigger = page.locator('[data-testid="menu-run"] .menu-trigger');
  const item = page.locator(`[data-testid="${testId}"]`);
  await expect
    .poll(
      async () => {
        if (await item.isVisible().catch(() => false)) return true;
        await trigger.click({ timeout: 5_000 }).catch(() => undefined);
        return item.isVisible().catch(() => false);
      },
      { timeout: 30_000 },
    )
    .toBe(true);
  await item.click();
}

/** Pick a revision radio by keyboard (focus + Space), as a user would. */
async function pickRevisionByKeyboard(page: Page, testId: string): Promise<void> {
  const radio = page.locator(`[data-testid="${testId}"]`);
  await radio.focus();
  await page.keyboard.press("Space");
  await expect(radio).toBeChecked({ timeout: 10_000 });
}

async function confirmAndCaptureDownload(
  page: Page,
  zipPath: string,
): Promise<void> {
  const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator('[data-testid="play-window-confirm-btn"]').click();
  const download = await downloadPromise;
  mkdirSync(OUT_DIR, { recursive: true });
  await download.saveAs(zipPath);
  await expect(
    page.locator('[data-testid="play-window-result-command"]'),
  ).toBeVisible({ timeout: 30_000 });
}

/** Extract with python3 zipfile (independent of the product zip reader). */
function extractZip(zipPath: string, outDir: string): void {
  execFileSync("python3", [
    "-c",
    "import sys,zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])",
    zipPath,
    outDir,
  ]);
}

function sha256File(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

// ── the spec ─────────────────────────────────────────────────────────

test.describe("TASK-581 play in native window (explicit handoff)", () => {
  test.setTimeout(420_000);

  test("current-scene snapshot + project-from-start + cancel + second origin", async ({
    browser,
  }) => {
    const context = await browser.newContext({ acceptDownloads: true });
    const page = await context.newPage();

    // ── Origin A: two saved scenes, then a dirty edit on A ──
    await openFreshEditor(page, ORIGIN_A);
    await buildSavedScene(page, SCENE_A);
    await buildSavedScene(page, SCENE_B);
    await clickTabDiscardingIfGuarded(page, SCENE_A);

    await addEntity(page);
    await expectHierarchy(page, 2);
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 10_000 });

    // Baselines AFTER the dirty edit: cancel/snapshot must not
    // move OPFS, the dirty state, or the revision token from here.
    const opfsBefore = await opfsSnapshot(page);
    const revisionBefore = await sceneRevisionToken(page);

    // ── Cancel lane: Escape closes, nothing changes ──
    await openRunMenuItem(
      page,
      "menu-item-play-window-current-scene",
    );
    const dialog = page.locator('[data-testid="play-window-dialog"]');
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(page.locator('[data-testid="play-window-origin"]')).toContainText(
      ":53181",
    );
    await expect(
      page.locator('[data-testid="play-window-mode-current"]'),
    ).toBeChecked();
    // No revision picked yet → Confirm must stay disabled.
    await expect(
      page.locator('[data-testid="play-window-confirm-btn"]'),
    ).toBeDisabled();
    await page.keyboard.press("Escape");
    await expect(dialog).toHaveCount(0, { timeout: 10_000 });
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 10_000 });
    await expectHierarchy(page, 2);
    eqOpfs(await opfsSnapshot(page), opfsBefore, "cancel: OPFS unchanged");
    if (revisionBefore !== null) {
      expect(await sceneRevisionToken(page)).toBe(revisionBefore);
    }

    // ── Snapshot lane (keyboard): dirty edit goes ONLY into the zip ──
    await openRunMenuItem(page, "menu-item-play-window-current-scene");
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await pickRevisionByKeyboard(page, "play-window-revision-snapshot");
    await confirmAndCaptureDownload(page, ZIP_A);

    const command = await page
      .locator('[data-testid="play-window-result-command"]')
      .innerText();
    const shownSha = (
      await page.locator('[data-testid="play-window-result-sha"]').innerText()
    ).trim();
    expect(command).toContain(
      `play-window --scene 'bevy2d-play-window-files/scenes/${SCENE_A}.scene.json' --project bevy2d-play-window-files`,
    );
    expect(sha256File(ZIP_A)).toBe(shownSha);
    // eslint-disable-next-line no-console
    console.log(`TASK581[package-sha256] ${shownSha}`);
    await page.screenshot({ path: SCREENSHOT_PATH });
    await page.locator('[data-testid="play-window-close-btn"]').click();
    await expect(dialog).toHaveCount(0, { timeout: 10_000 });

    // Draft + OPFS + history token untouched by the snapshot.
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 10_000 });
    await expectHierarchy(page, 2);
    eqOpfs(await opfsSnapshot(page), opfsBefore, "snapshot: OPFS unchanged");
    if (revisionBefore !== null) {
      expect(await sceneRevisionToken(page)).toBe(revisionBefore);
    }

    const extractA = join(OUT_DIR, "extract-current");
    extractZip(ZIP_A, extractA);
    const handoff = JSON.parse(
      readFileSync(join(extractA, "play-window-handoff.json"), "utf-8"),
    );
    expect(handoff.format).toBe("bevy2d-play-window-handoff");
    expect(handoff.mode).toBe("current-scene");
    expect(handoff.revision).toBe("snapshot");
    expect(handoff.targetScenePath).toBe(`scenes/${SCENE_A}.scene.json`);
    const packagedScene = JSON.parse(
      readFileSync(join(extractA, "scenes", `${SCENE_A}.scene.json`), "utf-8"),
    );
    expect(packagedScene.entities).toHaveLength(2);
    const savedScene = JSON.parse(
      await page.evaluate(async (path) => {
        const w = window as any;
        const loaded = await w.opfs_load_binary(path);
        return new TextDecoder().decode(loaded.value);
      }, `scenes/${SCENE_A}.scene.json`),
    );
    expect(savedScene.entities).toHaveLength(1);

    // ── Project-from-start lane ──
    await openRunMenuItem(page, "menu-item-play-window-project-start");
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(
      page.locator('[data-testid="play-window-mode-start"]'),
    ).toBeChecked();
    await pickRevisionByKeyboard(page, "play-window-revision-snapshot");
    await confirmAndCaptureDownload(page, ZIP_START);
    const startCommand = await page
      .locator('[data-testid="play-window-result-command"]')
      .innerText();
    const startSha = (
      await page.locator('[data-testid="play-window-result-sha"]')
        .innerText()
    ).trim();
    expect(sha256File(ZIP_START)).toBe(startSha);
    await page.locator('[data-testid="play-window-close-btn"]').click();
    await expect(dialog).toHaveCount(0, { timeout: 10_000 });

    const extractStart = join(OUT_DIR, "extract-start");
    extractZip(ZIP_START, extractStart);
    const startHandoff = JSON.parse(
      readFileSync(join(extractStart, "play-window-handoff.json"), "utf-8"),
    );
    expect(startHandoff.mode).toBe("project-start");
    expect(startHandoff.startResolution).toContain("active_scene");
    // Independent expectation, derived from the extracted package
    // only: active_scene (scene_id / name / file stem) → first
    // resolvable scenes[] entry → first scene file. A GUI-saved
    // project.json may declare no active_scene at all (observed:
    // `active_scene: null`), which must land on scenes[0] WITH the
    // fallback declared — never a silent substitution.
    const projectJson = JSON.parse(
      readFileSync(join(extractStart, "project.json"), "utf-8"),
    );
    const declared =
      typeof projectJson.active_scene === "string"
        ? projectJson.active_scene
        : "";
    const listed: string[] = Array.isArray(projectJson.scenes)
      ? projectJson.scenes
      : [];
    const sceneFiles = ["PW581A", "PW581B"].map((n) => ({
      path: `scenes/${n}.scene.json`,
      doc: JSON.parse(
        readFileSync(join(extractStart, "scenes", `${n}.scene.json`), "utf-8"),
      ) as { scene_id?: string; name?: string },
    }));
    const byToken = (token: string) =>
      sceneFiles.find(
        (s) =>
          s.doc.scene_id === token ||
          s.doc.name === token ||
          s.path === `scenes/${token}.scene.json`,
      );
    const expectedPath =
      (declared ? byToken(declared)?.path : undefined) ??
      listed.map((t) => byToken(t)?.path).find((p) => p !== undefined) ??
      sceneFiles[0].path;
    expect(startHandoff.targetScenePath).toBe(expectedPath);
    expect(startCommand).toContain(
      `play-window --scene 'bevy2d-play-window-files/${startHandoff.targetScenePath}'`,
    );
    // eslint-disable-next-line no-console
    console.log(
      `TASK581[start] declared=${declared} target=${startHandoff.targetScenePath} resolution=${startHandoff.startResolution}`,
    );

    // ── Save-first lane: persist A, then package that revision ──
    await openRunMenuItem(page, "menu-item-play-window-current-scene");
    await expect(dialog).toBeVisible({ timeout: 15_000 });
    await expect(activeDirtyDot(page)).toBeVisible({ timeout: 10_000 });
    await pickRevisionByKeyboard(page, "play-window-revision-save");
    await confirmAndCaptureDownload(page, ZIP_SAVE);
    const saveCommand = await page
      .locator('[data-testid="play-window-result-command"]')
      .innerText();
    expect(saveCommand).toContain(
      `play-window --scene 'bevy2d-play-window-files/scenes/${SCENE_A}.scene.json'`,
    );
    await page.locator('[data-testid="play-window-close-btn"]').click();
    await expect(dialog).toHaveCount(0, { timeout: 10_000 });
    // The user's explicit choice DID save (unlike the snapshot):
    await expect(activeDirtyDot(page)).toHaveCount(0, { timeout: 15_000 });
    const extractSave = join(OUT_DIR, "extract-save-first");
    extractZip(ZIP_SAVE, extractSave);
    const saveHandoff = JSON.parse(
      readFileSync(join(extractSave, "play-window-handoff.json"), "utf-8"),
    );
    expect(saveHandoff.revision).toBe("saved-after-save");
    const packagedSaved = JSON.parse(
      readFileSync(join(extractSave, "scenes", `${SCENE_A}.scene.json`), "utf-8"),
    );
    expect(packagedSaved.entities).toHaveLength(2);
    const opfsSaved = JSON.parse(
      await page.evaluate(async (path) => {
        const w = window as any;
        const loaded = await w.opfs_load_binary(path);
        return new TextDecoder().decode(loaded.value);
      }, `scenes/${SCENE_A}.scene.json`),
    );
    expect(opfsSaved.entities).toHaveLength(2);

    // ── Integrated Play still works after the handoff lanes ──
    await page.locator('[data-testid="play-btn"]').click();
    await expect(
      page.locator('[data-testid="play-preview-banner"]'),
    ).toBeVisible({ timeout: 20_000 });
    await page.locator('[data-testid="play-preview-exit"]').click();
    await expect(
      page.locator('[data-testid="play-preview-banner"]'),
    ).toHaveCount(0, { timeout: 20_000 });
    // Saved by the save-first lane above; Play entry/exit must
    // not have dirtied it.
    await expect(activeDirtyDot(page)).toHaveCount(0, { timeout: 10_000 });
    await expectHierarchy(page, 2);

    // ── Second origin: port change does not carry OPFS over ──
    const pageB = await context.newPage();
    await openFreshEditor(pageB, ORIGIN_B);
    await expect(
      pageB.locator(`[data-testid="scene-tab-${SCENE_A}"]`),
    ).toHaveCount(0);
    await expect(
      pageB.locator(`[data-testid="scene-tab-${SCENE_B}"]`),
    ).toHaveCount(0);
    await openRunMenuItem(pageB, "menu-item-play-window-current-scene");
    await expect(
      pageB.locator('[data-testid="play-window-dialog"]'),
    ).toBeVisible({ timeout: 15_000 });
    await expect(
      pageB.locator('[data-testid="play-window-origin"]'),
    ).toContainText(":53182");
    await pageB.keyboard.press("Escape");
    await expect(
      pageB.locator('[data-testid="play-window-dialog"]'),
    ).toHaveCount(0, { timeout: 10_000 });

    // Keep the downloaded fixtures readable for the report.
    writeFileSync(join(OUT_DIR, "done.txt"), "task581 spec PASS\n");

    await context.close();
  });
});

function eqOpfs(
  actual: Record<string, string>,
  expected: Record<string, string>,
  label: string,
): void {
  expect(actual, label).toEqual(expected);
}
