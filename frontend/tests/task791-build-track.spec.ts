/**
 * TASK-791 — seguir el mismo build desde preparación hasta
 * exportación, por ID, en la ventana Entrega (Build Game).
 *
 * Real evidence over the GUI + OPFS + the downloaded package
 * (own vite port via playwright.task791.config.ts; the shared
 * :5173 dev server is never touched):
 * - AC1 opening: Entrega shows the start scene (active_scene),
 *   the Linux target as the only distribution target, and —
 *   when the project carries one — the campaign manifest with
 *   its entry level; dependency diagnostics for unresolved
 *   dynamic-resource references block with the attempted path.
 * - AC1 tracking: one operation id names preparation (visible
 *   during the slowed phases), cancellation (nothing
 *   downloaded), verification/done, and failure.
 * - AC3 no host: the done screen shows the PENDING host
 *   request (operation id + packed revision, executed:false)
 *   instead of pretending a native build ran; destinations
 *   outside the project (`..`, absolute) are refused by name.
 * - AC3 preservation: a controlled failure after a successful
 *   preparation keeps the previous package's SHA-256 visible
 *   and downloads nothing new.
 * - AC2 native parity (bounded): the extracted real package
 *   resolves under `editor-build-cli plan` to the SAME
 *   revision the dialog pinned, and `build` with a wrong
 *   `--expected-revision` refuses `revision_conflict` creating
 *   nothing. Full native assembly + export execution is
 *   TASK-586's lane and is NOT_RUN here by design (declared,
 *   not faked): the dialog's exact build/export commands are
 *   asserted as text, including the revision pin and the
 *   export-by-id form bound to the package SHA.
 *
 * Config: playwright.task791.config.ts (port 53791).
 * Screenshot: $TMPDIR/task791/task791-build-track.png
 */
import { expect, Page, test } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { dismissOnboardingIfVisible } from "./helpers/canonical-ui";

const ORIGIN = "http://localhost:53791";
const WASM_LOAD_TIMEOUT = 120_000;
const SCENE_A = "BE791A";
const SCENE_B = "BE791B";
const OUT_DIR = join(process.env.TMPDIR ?? "/tmp", "task791");
const ZIP_PATH = join(OUT_DIR, "bevy2d-build-export.zip");
const SCREENSHOT_PATH = join(OUT_DIR, "task791-build-track.png");
const REPO_ROOT = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
const OP_ID_RE = /^op_\d+_[a-z0-9]+$/;
const OP_TOKEN_RE = /op_\d+_[a-z0-9]+/;

// ── GUI helpers (mirrors task586) ───────────────────────────────────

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
    ":53791",
  );
}

async function closeDialogByEscape(page: Page): Promise<void> {
  await page.keyboard.press("Escape");
  await expect(dialog(page)).toHaveCount(0, { timeout: 10_000 });
}

async function activateByKeyboard(page: Page, testId: string): Promise<void> {
  const target = page.locator(`[data-testid="${testId}"]`);
  await target.focus();
  await expect(target).toBeFocused();
  await page.keyboard.press("Enter");
}

function sha256File(path: string): string {
  return createHash("sha256").update(readFileSync(path)).digest("hex");
}

// ── Native CLI (bounded parity lane) ────────────────────────────────

function resolveBuildCli(): string {
  const candidates = [
    process.env.EDITOR_BUILD_CLI,
    process.env.CARGO_TARGET_DIR
      ? join(process.env.CARGO_TARGET_DIR, "debug/editor-build-cli")
      : undefined,
    join(REPO_ROOT, "target/debug/editor-build-cli"),
    join(REPO_ROOT, "target/release/editor-build-cli"),
  ].filter((p): p is string => !!p);
  const found = candidates.find((p) => existsSync(p));
  if (!found) {
    throw new Error(
      "editor-build-cli binary not found; set EDITOR_BUILD_CLI or CARGO_TARGET_DIR",
    );
  }
  return found;
}

// ── the spec ─────────────────────────────────────────────────────────

test.describe("TASK-791 Entrega tracked by operation id (pending host, native parity lane)", () => {
  test.setTimeout(900_000);

  test("opening facts → cancel by id → pending request → stale refusal → previous preserved", async ({
    browser,
  }) => {
    const context = await browser.newContext({ acceptDownloads: true });
    const page = await context.newPage();
    let downloadCount = 0;
    page.on("download", () => {
      downloadCount += 1;
    });

    // ── Seed: two saved scenes + project order via the real GUI ──
    await openFreshEditor(page);
    await buildSavedScene(page, SCENE_A);
    await buildSavedScene(page, SCENE_B);
    await clickTabDiscardingIfGuarded(page, SCENE_A);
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
      doc.name = "Be791 Game";
      doc.version = "7.9.1";
      doc.scenes = [idB, idA];
      doc.active_scene = idB;
    });
    const sceneABytes = await opfsReadText(page, `scenes/${SCENE_A}.scene.json`);
    const sceneBBytes = await opfsReadText(page, `scenes/${SCENE_B}.scene.json`);

    // ── AC1 opening: start scene, Linux target, no campaign yet ──
    await openBuildGame(page);
    await expect(
      page.locator('[data-testid="build-export-plan-summary"]'),
    ).toContainText("Be791 Game v7.9.1");
    await expect(page.locator('[data-testid="build-export-target"]')).toHaveValue(
      "linux",
    );
    await expect(
      page.locator(`[data-testid="build-export-scene-${SCENE_B}"]`),
    ).toBeChecked();
    await expect(page.locator('[data-testid="build-export-campaign"]')).toHaveCount(0);
    await expect(
      page.locator('[data-testid="build-export-diagnostic-missing_dependency"]'),
    ).toHaveCount(0);

    // ── AC3: destinations outside the project refused by name ──
    const destination = page.locator('[data-testid="build-export-destination"]');
    await expect(destination).toHaveValue("dist/games/be791-game");
    await destination.fill("../outside-791");
    await expect(
      page.locator('[data-testid="build-export-diagnostic-destination_escapes"]'),
    ).toContainText("inside the working directory");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeDisabled();
    await destination.fill("/abs/outside-791");
    await expect(
      page.locator('[data-testid="build-export-diagnostic-destination_absolute"]'),
    ).toContainText("absolute");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeDisabled();
    await destination.fill("dist/games/be791-game");
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeEnabled();
    await closeDialogByEscape(page);

    // ── AC1 opening with campaign: entry level named ──
    await opfsWriteText(
      page,
      "campaign.json",
      `${JSON.stringify({
        levels: [
          { id: idB, next: idA },
          { id: idA },
        ],
      })}\n`,
    );
    await openBuildGame(page);
    await expect(page.locator('[data-testid="build-export-campaign"]')).toContainText(
      "campaign.json",
    );
    await expect(page.locator('[data-testid="build-export-campaign"]')).toContainText(
      idB,
    );
    await expect(page.locator('[data-testid="build-export-campaign"]')).toContainText(
      "entry level",
    );
    await closeDialogByEscape(page);
    await opfsDelete(page, "campaign.json");

    // ── AC1 dependency diagnostics: unresolved dynamic ref blocks ──
    const betaDoc = JSON.parse(sceneBBytes) as Record<string, unknown>;
    betaDoc.resources = ["ghost-791.png"];
    await opfsWriteText(
      page,
      `scenes/${SCENE_B}.scene.json`,
      `${JSON.stringify(betaDoc)}\n`,
    );
    await openBuildGame(page);
    await expect(
      page.locator('[data-testid="build-export-diagnostic-missing_dependency"]'),
    ).toContainText("ghost-791.png");
    await expect(
      page.locator('[data-testid="build-export-diagnostic-missing_dependency"]'),
    ).toContainText(`resources/ghost-791.png`);
    await expect(page.locator('[data-testid="build-export-confirm-btn"]')).toBeDisabled();
    await closeDialogByEscape(page);
    await opfsWriteText(page, `scenes/${SCENE_B}.scene.json`, sceneBBytes);

    // ── AC1 cancellation by id: visible during preparation ──
    await page.evaluate(() => {
      (window as unknown as Record<string, unknown>).__be586PhaseDelayMs = 700;
    });
    await openBuildGame(page);
    const downloadsBeforeCancel = downloadCount;
    await activateByKeyboard(page, "build-export-confirm-btn");
    await expect(
      page.locator('[data-testid="build-export-phase-collect"]'),
    ).toBeVisible({ timeout: 15_000 });
    const workingText = (
      await page.locator('[data-testid="build-export-operation-id"]').innerText()
    ).trim();
    const workingOpId = workingText.match(OP_TOKEN_RE)?.[0] ?? "";
    expect(workingOpId, workingText).toMatch(OP_ID_RE);
    await activateByKeyboard(page, "build-export-cancel-phase-btn");
    await expect(
      page.locator('[data-testid="build-export-destination"]'),
    ).toBeVisible({ timeout: 15_000 });
    await page.waitForTimeout(2000);
    expect(downloadCount).toBe(downloadsBeforeCancel);
    await page.evaluate(() => {
      (window as unknown as Record<string, unknown>).__be586PhaseDelayMs = 0;
    });

    // ── Main preparation: pending host request, never "built" ──
    const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
    await activateByKeyboard(page, "build-export-confirm-btn");
    const download = await downloadPromise;
    mkdirSync(OUT_DIR, { recursive: true });
    await download.saveAs(ZIP_PATH);
    await expect(
      page.locator('[data-testid="build-export-result-command"]'),
    ).toBeVisible({ timeout: 30_000 });
    const pending = page.locator(
      '[data-testid="build-export-pending-host-request"]',
    );
    await expect(pending).toContainText("Pending host build request");
    await expect(pending).toContainText("has NOT run");
    await expect(pending).toContainText("executed: false");
    const doneOpId = (
      await page.locator('[data-testid="build-export-result-operation-id"]').innerText()
    ).trim();
    expect(doneOpId).toMatch(OP_ID_RE);
    expect(
      (
        await page
          .locator('[data-testid="build-export-pending-operation-id"]')
          .innerText()
      ).trim(),
    ).toBe(doneOpId);
    const revision791 = (
      await page.locator('[data-testid="build-export-result-revision"]').innerText()
    ).trim();
    expect(revision791).toMatch(/^[0-9a-f]{64}$/);
    const shownSha = (
      await page.locator('[data-testid="build-export-result-sha"]').innerText()
    ).trim();
    expect(sha256File(ZIP_PATH)).toBe(shownSha);
    const buildCommand = await page
      .locator('[data-testid="build-export-result-command"]')
      .innerText();
    expect(buildCommand).toContain(`--expected-revision '${revision791}'`);
    expect(buildCommand).toContain("--target 'linux'");
    await page.screenshot({ path: SCREENSHOT_PATH });
    // eslint-disable-next-line no-console
    console.log(
      `TASK791[tracked] operation=${doneOpId} revision=${revision791} package_sha256=${shownSha}`,
    );

    // Export-by-id GUI lane: the shown package SHA binds the
    // export command (native execution stays TASK-586's lane).
    const exportIdInput = page.locator(
      '[data-testid="build-export-export-build-id"]',
    );
    await exportIdInput.focus();
    await page.keyboard.press("Control+a");
    await page.keyboard.type(shownSha);
    const exportCommand = await page
      .locator('[data-testid="build-export-export-command"]')
      .innerText({ timeout: 10_000 });
    expect(exportCommand).toContain(`--id '${shownSha}'`);
    expect(exportCommand).toContain("export-game.sh verify --tar");

    // ── AC2 native parity (bounded): plan recovers the same
    // revision; a stale pin refuses and creates nothing. ──
    const cli = resolveBuildCli();
    const extractDir = join(OUT_DIR, "extract");
    const unzip = spawnSync(
      "bash",
      ["-c", `unzip -o ${JSON.stringify(ZIP_PATH)} -d ${JSON.stringify(extractDir)}`],
      { encoding: "utf-8", timeout: 120_000 },
    );
    expect(unzip.status, unzip.stderr).toBe(0);
    const manifest = JSON.parse(
      readFileSync(join(extractDir, "build-export-handoff.json"), "utf-8"),
    );
    expect(manifest.fingerprintBefore).toBe(revision791);
    // Fake template file: plan/stale routes never execute it
    // (existence only); assembly execution is NOT_RUN here.
    const fakeTpl = join(OUT_DIR, "fake-play-window");
    writeFileSync(fakeTpl, "#!/bin/sh\necho play-window\n", { mode: 0o755 });
    const planRun = spawnSync(
      cli,
      ["plan", "--project-dir", extractDir, "--template", fakeTpl],
      { encoding: "utf-8", timeout: 120_000 },
    );
    expect(planRun.status, planRun.stderr).toBe(0);
    const planV = JSON.parse(planRun.stdout);
    expect(planV.identity.revision).toBe(revision791);
    const staleOut = join(OUT_DIR, "stale-out");
    const staleRun = spawnSync(
      cli,
      [
        "build",
        "--project-dir",
        extractDir,
        "--out",
        staleOut,
        "--template",
        fakeTpl,
        "--expected-revision",
        "0".repeat(64),
      ],
      { encoding: "utf-8", timeout: 120_000 },
    );
    expect(staleRun.status).toBe(1);
    const staleV = JSON.parse(staleRun.stderr);
    expect(staleV.error.code).toBe("revision_conflict");
    expect(existsSync(staleOut)).toBe(false);
    // eslint-disable-next-line no-console
    console.log(
      `TASK791[native-parity] plan revision matches dialog; stale build refused revision_conflict, nothing created`,
    );
    await closeDialogByEscape(page);

    // ── AC3: controlled failure preserves the previous package ──
    await openBuildGame(page);
    await opfsDelete(page, `scenes/${SCENE_A}.scene.json`);
    const downloadsBeforeFailure = downloadCount;
    await activateByKeyboard(page, "build-export-confirm-btn");
    await expect(page.locator('[data-testid="build-export-error"]')).toBeVisible({
      timeout: 30_000,
    });
    const failedText = (
      await page
        .locator('[data-testid="build-export-error-operation-id"]')
        .innerText()
    ).trim();
    const failedOpId = failedText.match(OP_TOKEN_RE)?.[0] ?? "";
    expect(failedOpId, failedText).toMatch(OP_ID_RE);
    expect(failedOpId).not.toBe(doneOpId);
    await expect(
      page.locator('[data-testid="build-export-previous-package"]'),
    ).toContainText("Previous package preserved");
    expect(
      (
        await page
          .locator('[data-testid="build-export-previous-package-sha"]')
          .innerText()
      ).trim(),
    ).toBe(shownSha);
    expect(downloadCount).toBe(downloadsBeforeFailure);
    await opfsWriteText(page, `scenes/${SCENE_A}.scene.json`, sceneABytes);
    await activateByKeyboard(page, "build-export-back-btn");
    await expect(
      page.locator('[data-testid="build-export-destination"]'),
    ).toBeVisible({ timeout: 15_000 });
    await closeDialogByEscape(page);
  });
});
