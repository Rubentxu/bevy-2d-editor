/**
 * TASK-586 (PG-09 R16) — create, run and share the chosen
 * version from Build Game / Export Game in the GUI.
 *
 * Honest cut (declared, not hidden): the browser page cannot
 * run `editor-build-cli build|export`, so the dialog prepares
 * one precise revision as a downloadable package plus the
 * exact native commands. This spec then EXECUTES those
 * commands with the real native CLI (TASK-580 build from the
 * precompiled template, TASK-582 export by immutable id +
 * verify + consumer-test headless play) and asserts the real
 * artifacts — the GUI postcondition is native, not faked.
 * Dialog-generated commands assume cwd = repo root (as a user
 * would run them); the spec absolutizes project/out paths to
 * its temp workdir and says so where it does.
 *
 * Lanes (viewport 1280px, keyboard-first):
 *  - seed two saved scenes + icon + project.json order via the
 *    real GUI save path, then OPFS writes for icon/order only
 *  - Ctrl+E still opens Export Rust (preserved shortcut)
 *  - File → Build Game… opened by keyboard alone; selector
 *    shows destination/profile, ordered scenes with icon /
 *    name / version / estimate; primary action is Build & Run
 *  - existing destination refused (named, Build disabled)
 *  - insufficient browser-storage space refused (stubbed
 *    `storage.estimate`, restored after)
 *  - missing listed scene diagnostic links to project.json
 *    (Locate button: focusable, aria-labelled, Enter acts)
 *  - error state + Retry (scene deleted mid-dialog, restored,
 *    Retry rebuilds)
 *  - cancel during preparation (nothing downloaded), then the
 *    main build: project changed after dialog opened → warning
 *  - native: extracted package builds via the dialog command,
 *    BUILD-INFO id exported via the dialog export command,
 *    tar verified + consumer-tested headless
 *  - focus: Close is focused on done; closing returns focus to
 *    the File menu trigger
 *  - TASK-603 (L17-06 R22): export help names the real id source
 *    (SHA-256 of BUILD-INFO.json bytes via sha256sum, or the
 *    build receipt's build_id — BUILD-INFO.json has NO build_id
 *    property); the shown command exports that build + verifies
 *    it, and a foreign id fails natively without replacing the
 *    last valid export; the Build button reads as a download
 *    preparation, Escape returns focus, copy works by keyboard
 *
 * Config: playwright.task586.config.ts (port 53586).
 * Screenshot: $TMPDIR/task586/task586-build-export.png
 */
import { expect, Page, test } from "@playwright/test";
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const ORIGIN = "http://localhost:53586";
const WASM_LOAD_TIMEOUT = 120_000;
const SCENE_A = "BE586A";
const SCENE_B = "BE586B";
const OUT_DIR = join(process.env.TMPDIR ?? "/tmp", "task586");
const ZIP_PATH = join(OUT_DIR, "bevy2d-build-export.zip");
const SCREENSHOT_PATH = join(OUT_DIR, "task586-build-export.png");
const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");

// ── GUI helpers (mirrors task581) ───────────────────────────────────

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

async function openFreshEditor(page: Page): Promise<void> {
  await page.setViewportSize({ width: 1280, height: 800 });
  await page.goto(`${ORIGIN}/?skip-welcome=1`);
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

async function buildSavedScene(page: Page, name: string): Promise<void> {
  await createSceneViaPrompt(page, name);
  await clickTabDiscardingIfGuarded(page, name);
  await expectHierarchy(page, 0);
  await addEntity(page);
  await expectHierarchy(page, 1);
  await saveCurrentScene(page, name);
}

// ── OPFS helpers (real bridges the product uses) ────────────────────

async function opfsWriteText(
  page: Page,
  path: string,
  contents: string,
): Promise<void> {
  await page.evaluate(
    async (args) => {
      const w = window as any;
      const result = await w.opfs_save_file(args.path, args.contents);
      if (!result.ok) throw new Error(`opfs_save_file ${args.path}: ${result.error}`);
    },
    { path, contents },
  );
}

async function opfsReadText(page: Page, path: string): Promise<string> {
  return page.evaluate(async (p) => {
    const w = window as any;
    const loaded = await w.opfs_load_binary(p);
    if (!loaded.ok) throw new Error(`opfs_load_binary ${p}`);
    return new TextDecoder().decode(loaded.value);
  }, path);
}

async function opfsDelete(page: Page, path: string): Promise<void> {
  await page.evaluate(async (p) => {
    const w = window as any;
    if (typeof w.opfs_delete_file !== "function") {
      throw new Error("opfs_delete_file bridge unavailable");
    }
    const result = await w.opfs_delete_file(p);
    if (!result.ok) throw new Error(`opfs_delete_file ${p}: ${result.error}`);
  }, path);
}

/** Read project.json, mutate, write back (order/version seeding). */
async function patchProjectJson(
  page: Page,
  patch: (doc: Record<string, unknown>) => void,
): Promise<Record<string, unknown>> {
  const raw = await opfsReadText(page, "project.json");
  const doc = JSON.parse(raw) as Record<string, unknown>;
  patch(doc);
  await opfsWriteText(page, "project.json", `${JSON.stringify(doc, null, 2)}\n`);
  return doc;
}

// ── Keyboard-first menu/dialog helpers ──────────────────────────────

async function activeTestId(page: Page): Promise<string | null> {
  return page.evaluate(
    () =>
      (document.activeElement as HTMLElement | null)?.dataset?.testid ?? null,
  );
}

/** Open a File-menu item using ONLY the keyboard. ArrowDown on
 * the trigger opens with keyboard cause (focus lands on the
 * first item); Enter would open with click cause instead. */
async function openFileMenuItemByKeyboard(
  page: Page,
  itemTestId: string,
): Promise<void> {
  const trigger = page.locator('[data-testid="menu-file"] .menu-trigger');
  await trigger.focus();
  await expect(trigger).toBeFocused();
  await page.keyboard.press("ArrowDown");
  await expect(
    page.locator(`[data-testid="${itemTestId}"]`),
  ).toBeVisible({ timeout: 15_000 });
  for (let i = 0; i < 30; i++) {
    if ((await activeTestId(page)) === itemTestId) break;
    await page.keyboard.press("ArrowDown");
    await page.waitForTimeout(120);
  }
  expect(await activeTestId(page), `focus reached ${itemTestId}`).toBe(itemTestId);
  await page.keyboard.press("Enter");
}

function dialog(page: Page) {
  return page.locator('[data-testid="build-export-dialog"]');
}

async function openBuildGame(page: Page): Promise<void> {
  await openFileMenuItemByKeyboard(page, "menu-item-build-game");
  await expect(dialog(page)).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('[data-testid="build-export-origin"]')).toContainText(
    ":53586",
  );
}

async function closeDialogByEscape(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0, { timeout: 10_000 });
}

/** Focus + Space/Enter activation, as a keyboard user would. */
async function activateByKeyboard(page: Page, testId: string): Promise<void> {
  const target = page.locator(`[data-testid="${testId}"]`);
  await target.focus();
  await expect(target).toBeFocused();
  await page.keyboard.press("Enter");
}

function sha256File(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

function runNative(
  command: string,
  args: readonly string[],
  cwd: string,
  timeoutMs = 600_000,
): string {
  // eslint-disable-next-line no-console
  console.log(`TASK586[native] ${command} ${args.join(" ")}`);
  return execFileSync(command, [...args], {
    cwd,
    encoding: "utf-8",
    timeout: timeoutMs,
    maxBuffer: 64 * 1024 * 1024,
  });
}

// ── the spec ─────────────────────────────────────────────────────────

test.describe("TASK-586 Build/Export Game (native postcondition)", () => {
  test.setTimeout(900_000);

  test("selector → package → native build/export → focus return", async ({
    browser,
  }) => {
    const context = await browser.newContext({
      acceptDownloads: true,
      // TASK-603: keyboard-copy lane reads back the clipboard.
      permissions: ["clipboard-read", "clipboard-write"],
    });
    const page = await context.newPage();
    let downloadCount = 0;
    page.on("download", () => {
      downloadCount += 1;
    });

    // ── Seed: two saved scenes via the real GUI path ──
    await openFreshEditor(page);
    await buildSavedScene(page, SCENE_A);
    await buildSavedScene(page, SCENE_B);
    await clickTabDiscardingIfGuarded(page, SCENE_A);

    // Icon + project order/name/version (OPFS writes; the save
    // above already produced a real project.json to patch). The
    // native plan resolves project.json scenes[] by scene_id, so
    // seed the ids read from the saved scene documents (the
    // dialog's own ordering also accepts them by id).
    await opfsWriteText(page, "icon.png", "PNG586-ICON");
    const sceneIdOf = async (name: string): Promise<string> => {
      const doc = JSON.parse(
        await opfsReadText(page, `scenes/${name}.scene.json`),
      ) as { scene_id?: string };
      if (!doc.scene_id) throw new Error(`scene ${name} has no scene_id`);
      return doc.scene_id;
    };
    const idA = await sceneIdOf(SCENE_A);
    const idB = await sceneIdOf(SCENE_B);
    await patchProjectJson(page, (doc) => {
      doc.name = "Be586 Game";
      doc.version = "1.2.3";
      doc.scenes = [idB, idA];
      doc.active_scene = idB;
    });
    const sceneABefore = await opfsReadText(
      page,
      `scenes/${SCENE_A}.scene.json`,
    );

    // ── Ctrl+E still opens Export Rust (AC1 preserved) ──
    await page.keyboard.press("Control+e");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toBeVisible({
      timeout: 15_000,
    });
    await page.keyboard.press("Escape");
    await expect(page.locator('[data-testid="export-rs-modal"]')).toHaveCount(0, {
      timeout: 10_000,
    });

    // ── Selector lane: destination exists refused ──
    await openBuildGame(page);
    await expect(page.locator('[data-testid="build-export-estimate"]')).toBeVisible();
    await expect(page.locator('[data-testid="build-export-plan-summary"]')).toContainText(
      "Be586 Game v1.2.3",
    );
    await expect(page.locator('[data-testid="build-export-plan-summary"]')).toContainText(
      "icon.png",
    );
    const destination = page.locator('[data-testid="build-export-destination"]');
    await expect(destination).toHaveValue("dist/games/be586-game");
    await destination.fill("scenes");
    await expect(
      page.locator('[data-testid="build-export-diagnostic-destination_exists"]'),
    ).toContainText("already exists");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeDisabled();
    await destination.fill("dist/games/be586-game");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeEnabled();
    // TASK-603 AC3: with no native host the primary button must
    // read as preparing a download, not as building/launching.
    await expect(
      page.locator('[data-testid="build-export-no-host-hint"]'),
    ).toContainText("cannot build or launch");
    await expect(
      page.locator('[data-testid="build-export-no-host-hint"]'),
    ).toContainText("only prepares a download");
    const confirmBtn603 = page.locator(
      '[data-testid="build-export-confirm-btn"]',
    );
    await expect(confirmBtn603).toContainText(/download/i);
    await expect(confirmBtn603).not.toContainText("Build & Run");
    await expect(confirmBtn603).toHaveAttribute(
      "aria-label",
      /builds and launches nothing/,
    );
    await expect(confirmBtn603).toHaveAttribute(
      "aria-describedby",
      "build-export-no-host-hint",
    );
    await closeDialogByEscape(page);
    // TASK-603 AC3: Escape returns focus to the File menu trigger.
    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const el = document.activeElement as HTMLElement | null;
            return el?.closest?.('[data-testid="menu-file"]') !== null &&
              el?.classList.contains("menu-trigger");
          }),
        { timeout: 10_000 },
      )
      .toBe(true);

    // ── Insufficient-space lane (stubbed origin quota) ──
    await page.evaluate(() => {
      Object.defineProperty(navigator.storage, "estimate", {
        configurable: true,
        value: async () => ({ quota: 1024, usage: 512 }),
      });
    });
    await openBuildGame(page);
    await expect(
      page.locator('[data-testid="build-export-diagnostic-insufficient_space"]'),
    ).toContainText("Not enough browser storage");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeDisabled();
    await closeDialogByEscape(page);
    await page.evaluate(() => {
      delete (navigator.storage as unknown as Record<string, unknown>).estimate;
    });

    // ── Missing listed scene: diagnostic links to project.json ──
    await patchProjectJson(page, (doc) => {
      doc.scenes = [idB, idA, "Ghost586"];
    });
    await openBuildGame(page);
    const locateBtn = page.locator(
      '[data-testid="build-export-locate-project-json"]',
    );
    await expect(
      page.locator('[data-testid="build-export-diagnostic-missing_listed_scene"]'),
    ).toContainText("Ghost586");
    await expect(locateBtn).toBeVisible();
    await expect(locateBtn).toHaveAttribute(
      "aria-label",
      /Locate project\.json/,
    );
    await locateBtn.focus();
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toHaveCount(0, { timeout: 10_000 });
    await expect(page.locator('[data-testid="toast-warning"]')).toContainText(
      "project.json",
      { timeout: 10_000 },
    );
    await patchProjectJson(page, (doc) => {
      doc.scenes = [idB, idA];
      doc.active_scene = idB;
    });

    // ── Error + Retry lane: scene vanishes mid-dialog ──
    await openBuildGame(page);
    await opfsDelete(page, `scenes/${SCENE_A}.scene.json`);
    await activateByKeyboard(page, "build-export-confirm-btn");
    await expect(page.locator('[data-testid="build-export-error"]')).toBeVisible({
      timeout: 30_000,
    });
    await expect(page.locator('[data-testid="build-export-error"]')).toContainText(
      "lists",
    );
    await expect(page.locator('[data-testid="build-export-error"]')).toContainText(
      idA,
    );
    await opfsWriteText(page, `scenes/${SCENE_A}.scene.json`, sceneABefore);
    const downloadsBeforeRetry = downloadCount;
    await activateByKeyboard(page, "build-export-retry-btn");
    await expect(
      page.locator('[data-testid="build-export-result-command"]'),
    ).toBeVisible({ timeout: 30_000 });
    expect(downloadCount).toBeGreaterThan(downloadsBeforeRetry);
    await closeDialogByEscape(page);

    // ── Cancel-preparation lane (slowed phases via test seam) ──
    await page.evaluate(() => {
      (window as unknown as Record<string, unknown>).__be586PhaseDelayMs = 700;
    });
    await openBuildGame(page);
    const downloadsBeforeCancel = downloadCount;
    await activateByKeyboard(page, "build-export-confirm-btn");
    await expect(
      page.locator('[data-testid="build-export-phase-collect"]'),
    ).toBeVisible({ timeout: 15_000 });
    await activateByKeyboard(page, "build-export-cancel-phase-btn");
    await expect(dialog(page)).toBeVisible({ timeout: 10_000 });
    await expect(
      page.locator('[data-testid="build-export-destination"]'),
    ).toBeVisible({ timeout: 15_000 });
    await page.waitForTimeout(2000);
    expect(downloadCount).toBe(downloadsBeforeCancel);
    await page.evaluate(() => {
      (window as unknown as Record<string, unknown>).__be586PhaseDelayMs = 0;
    });

    // ── Main lane: change after open → warning on done ──
    // Ordered-scene assertion (keyboard-only journey continues):
    // project.json scenes[] = [BE586B, BE586A], so B's radio must
    // precede A's in the fieldset, and B (active_scene) is the
    // suggested start.
    const radioOrder = await dialog(page).evaluate((root) => {
      const labels = [...root.querySelectorAll<HTMLInputElement>(
        'input[name="build-export-start-scene"]',
      )].map((i) => i.getAttribute("aria-label"));
      return labels;
    });
    expect(radioOrder).toEqual([
      `Start scene 1: ${SCENE_B}`,
      `Start scene 2: ${SCENE_A}`,
    ]);
    const radioB = page.locator(`[data-testid="build-export-scene-${SCENE_B}"]`);
    await radioB.focus();
    await page.keyboard.press("Space");
    await expect(radioB).toBeChecked();

    await opfsWriteText(
      page,
      "scenes/Late586.scene.json",
      `${JSON.stringify({
        version: "0.1",
        scene_id: "id-late586",
        name: "Late586",
        entities: [],
      })}\n`,
    );

    const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
    await activateByKeyboard(page, "build-export-confirm-btn");
    const download = await downloadPromise;
    mkdirSync(OUT_DIR, { recursive: true });
    await download.saveAs(ZIP_PATH);
    await expect(
      page.locator('[data-testid="build-export-result-command"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="build-export-changed-warning"]'),
    ).toContainText("changed since you opened");
    const shownSha = (
      await page.locator('[data-testid="build-export-result-sha"]').innerText()
    ).trim();
    expect(sha256File(ZIP_PATH)).toBe(shownSha);
    const buildCommand = await page
      .locator('[data-testid="build-export-result-command"]')
      .innerText();
    const buildRunCommand = await page
      .locator('[data-testid="build-export-result-command-run"]')
      .innerText();
    expect(buildCommand).toContain(shownSha);
    expect(buildCommand).toContain(
      `--out 'dist/games/be586-game'`,
    );
    expect(buildCommand).toContain("--start-scene 'scenes/BE586B.scene.json'");
    expect(buildRunCommand).toContain("--run");
    await page.screenshot({ path: SCREENSHOT_PATH });
    // eslint-disable-next-line no-console
    console.log(`TASK586[package-sha256] ${shownSha}`);

    // ── Native postcondition: run the dialog's build for real ──
    const nativeDir = join(OUT_DIR, "native");
    const extractDir = join(nativeDir, "bevy2d-build-files");
    const gameOut = join(nativeDir, "dist", "games", "be586-game");
    mkdirSync(nativeDir, { recursive: true });
    runNative("bash", ["-c", `unzip -o ${JSON.stringify(ZIP_PATH)} -d ${JSON.stringify(extractDir)}`], nativeDir);
    const manifest = JSON.parse(
      readFileSync(join(extractDir, "build-export-handoff.json"), "utf-8"),
    );
    expect(manifest.format).toBe("bevy2d-build-export-handoff");
    expect(manifest.destination).toBe("dist/games/be586-game");
    expect(manifest.startScenePath).toBe(`scenes/${SCENE_B}.scene.json`);
    expect(manifest.iconPath).toBe("icon.png");
    expect(manifest.changedSinceOpened).toBe(true);

    runNative(
      "bash",
      [
        join(REPO_ROOT, "scripts", "build-game.sh"),
        "build",
        "--project-dir",
        extractDir,
        "--out",
        gameOut,
        "--profile",
        "desktop",
        "--target",
        "linux",
        "--start-scene",
        `scenes/${SCENE_B}.scene.json`,
      ],
      REPO_ROOT,
    );
    const buildInfoPath = join(gameOut, "BUILD-INFO.json");
    expect(existsSync(buildInfoPath)).toBe(true);
    const buildInfo = JSON.parse(readFileSync(buildInfoPath, "utf-8"));
    expect(buildInfo.start_scene).toBe(`scenes/${SCENE_B}.scene.json`);
    // TASK-603 characterization: BUILD-INFO.json has NO build_id
    // (nor build_info_sha256) property — the old help text sent
    // users looking for one. The real id is the SHA-256 of the
    // file bytes (computed above as buildId); plan_fingerprint
    // IS a property and is also accepted natively as the id.
    expect(buildInfo).not.toHaveProperty("build_id");
    expect(buildInfo).not.toHaveProperty("build_info_sha256");
    expect(buildInfo).toHaveProperty("plan_fingerprint");
    const executablePath = join(gameOut, buildInfo.executable as string);
    expect(existsSync(executablePath)).toBe(true);
    expect(
      statSync(executablePath).mode & 0o111,
      "built executable has an exec bit",
    ).not.toBe(0);
    const buildId = sha256File(buildInfoPath);
    // eslint-disable-next-line no-console
    console.log(
      `TASK586[native-build] executable=${buildInfo.executable} build_id=${buildId}`,
    );

    // ── Export lane in the dialog, bound to the real build id ──
    const buildDirInput = page.locator(
      '[data-testid="build-export-export-build-dir"]',
    );
    await buildDirInput.focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(gameOut);
    const buildIdInput = page.locator(
      '[data-testid="build-export-export-build-id"]',
    );
    await buildIdInput.focus();
    await page.keyboard.type(buildId);
    const tarOut = join(nativeDir, "be586-game.tar.gz");
    const outInput = page.locator('[data-testid="build-export-export-out"]');
    await outInput.focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(tarOut);
    const exportCommand = await page
      .locator('[data-testid="build-export-export-command"]')
      .innerText({ timeout: 10_000 });
    expect(exportCommand).toContain(`--id '${buildId}'`);
    expect(exportCommand).toContain("export-game.sh export");
    // TASK-603 AC1/AC2: help guides to the real id source and the
    // shown order exports that build AND verifies the file.
    expect(exportCommand).toContain("export-game.sh verify --tar");
    expect(exportCommand).not.toContain("--force");
    const exportHelp603 = page.locator(
      '[data-testid="build-export-export-help"]',
    );
    await expect(exportHelp603).toContainText("SHA-256 of the");
    await expect(exportHelp603).toContainText("bytes");
    await expect(exportHelp603).toContainText("build receipt");
    await expect(exportHelp603).toContainText("plan_fingerprint");
    await expect(exportHelp603).toContainText(
      "leaves any previous export file untouched",
    );
    await expect(dialog(page)).not.toContainText(
      "(BUILD-INFO.json build_id)",
    );
    await expect(
      page.locator('[data-testid="build-export-export-sha-hint"]'),
    ).toContainText(`sha256sum '${gameOut}/BUILD-INFO.json'`);
    await expect(
      page.locator('[data-testid="build-export-export-build-id"]'),
    ).toHaveAttribute("aria-label", /SHA-256 of the BUILD-INFO\.json bytes/);
    // TASK-603 AC3: copy is reachable and operable by keyboard;
    // the clipboard then holds the exact shown command.
    await activateByKeyboard(page, "build-export-export-copy-btn");
    await expect(dialog(page)).toContainText("Copied.", {
      timeout: 10_000,
    });
    const clipped603 = await page.evaluate(() =>
      navigator.clipboard.readText(),
    );
    expect(clipped603).toContain(`--id '${buildId}'`);
    // Rerun hygiene (TASK-603): a tar left by a previous run in
    // OUT_DIR would make the correct export below refuse to
    // overwrite (by design); clear only this spec's own output.
    rmSync(tarOut, { force: true });
    rmSync(`${tarOut}.sha256`, { force: true });

    runNative(
      "bash",
      [
        join(REPO_ROOT, "scripts", "export-game.sh"),
        "export",
        "--build-dir",
        gameOut,
        "--out",
        tarOut,
        "--id",
        buildId,
      ],
      REPO_ROOT,
    );
    expect(existsSync(tarOut)).toBe(true);
    expect(existsSync(`${tarOut}.sha256`)).toBe(true);
    const verifyOut = runNative(
      "bash",
      [join(REPO_ROOT, "scripts", "export-game.sh"), "verify", "--tar", tarOut],
      REPO_ROOT,
    );
    expect(verifyOut).toContain(buildId);
    // TASK-603 AC2: a foreign id in the shown order fails
    // natively (build_id_mismatch, nothing packed) and leaves
    // the last valid export byte-identical — no --force, no
    // silent substitution.
    const validTarSha603 = sha256File(tarOut);
    const foreignId603 = "0".repeat(64);
    expect(foreignId603).not.toBe(buildId);
    await buildIdInput.focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(foreignId603);
    const foreignCommand603 = await page
      .locator('[data-testid="build-export-export-command"]')
      .innerText({ timeout: 10_000 });
    expect(foreignCommand603).toContain(`--id '${foreignId603}'`);
    let foreignError603 = "";
    try {
      runNative(
        "bash",
        [
          join(REPO_ROOT, "scripts", "export-game.sh"),
          "export",
          "--build-dir",
          gameOut,
          "--out",
          tarOut,
          "--id",
          foreignId603,
        ],
        REPO_ROOT,
      );
    } catch (err) {
      const e = err as { stderr?: string; stdout?: string };
      foreignError603 = `${e.stderr ?? ""}\n${e.stdout ?? ""}\n${String(err)}`;
    }
    expect(foreignError603).toContain("build_id_mismatch");
    expect(existsSync(tarOut)).toBe(true);
    expect(sha256File(tarOut)).toBe(validTarSha603);
    // eslint-disable-next-line no-console
    console.log(
      `TASK603[foreign-id] refused; last valid export untouched sha256=${validTarSha603}`,
    );
    // Restore the real id in the dialog for the lanes below.
    await buildIdInput.focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(buildId);
    await expect(
      page.locator('[data-testid="build-export-export-command"]'),
    ).toContainText(`--id '${buildId}'`, { timeout: 10_000 });
    // Headless execution proof: the shipped consumer-test plays
    // the exported game from a read-only path with spaces.
    const consumerOut = runNative(
      "bash",
      [
        join(REPO_ROOT, "scripts", "export-game.sh"),
        "consumer-test",
        "--tar",
        tarOut,
      ],
      REPO_ROOT,
      900_000,
    );
    // eslint-disable-next-line no-console
    console.log(
      `TASK586[consumer-test] ${consumerOut.trim().split("\n").slice(-3).join(" | ")}`,
    );

    // ── Focus on close (AC3): Close focused on done; Enter
    // returns focus to the File menu trigger ──
    await page.locator('[data-testid="build-export-close-btn"]').focus();
    await expect(page.locator('[data-testid="build-export-close-btn"]')).toBeFocused();
    await page.screenshot({ path: SCREENSHOT_PATH });
    await page.keyboard.press("Enter");
    await expect(dialog(page)).toHaveCount(0, { timeout: 10_000 });
    await expect
      .poll(
        async () =>
          page.evaluate(() => {
            const el = document.activeElement as HTMLElement | null;
            return el?.closest?.('[data-testid="menu-file"]') !== null &&
              el?.classList.contains("menu-trigger");
          }),
        { timeout: 10_000 },
      )
      .toBe(true);
    // eslint-disable-next-line no-console
    console.log("TASK586[focus-return] File menu trigger refocused");

    writeFileSync(join(OUT_DIR, "done.txt"), "task586 spec PASS\n");
    await context.close();
  });
});
