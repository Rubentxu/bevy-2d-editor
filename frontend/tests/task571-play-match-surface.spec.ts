/**
 * TASK-571 — Win/lose surface and correct restart in GUI Play.
 *
 * The same flat scene (Player, 3 seeds in one lane, Goal, stationary
 * guardian) is played through BOTH routes:
 *  - GUI Play (this spec): the terminal state must be observable on
 *    the HUD (`game-overlay-outcome` / `game-overlay-match`), and
 *    Stop -> Play must respawn at the authored spawn with the seeds
 *    restored (score back to 0/3, first seed collectable again).
 *  - `play-scene` (spawned by this spec from the identical scene
 *    JSON): the RESULT outcome wire name must match the HUD's
 *    `data-outcome` (parity witness, AC3).
 *
 * Scene intake reuses the TASK-559 declared assist: the test process
 * wraps the scene JSON into a project-backup zip (store zip +
 * manifest + minimal project.json); the GUI File > Import Project
 * Backup control validates/restores/loads it. No product code writes
 * the scene; `page.evaluate` is never used to mutate state — driving
 * is real keyboard input and HUD reads are DOM reads.
 *
 * Prerequisite: `play-scene` binary built
 * (`bld rust cargo build -p editor-bevy --bin play-scene`) or set
 * PLAY_SCENE. The spec fails loudly if it is missing.
 *
 * Run: cd frontend && npx playwright test
 *        tests/task571-play-match-surface.spec.ts
 *        --config=playwright.task571.config.ts --reporter=line
 * Port: 53171 (own vite; :5173 never touched).
 * Screenshots: os.tmpdir()/task571-shots/.
 *
 * @full — needs the WASM engine + OPFS, like task557/task559.
 */

import { test, expect, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import * as fs from "node:fs";
import * as os from "node:os";
import * as path from "node:path";
import { fileURLToPath } from "node:url";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import {
  snapshot as snapshotCanonical,
  dismissOnboardingIfVisible,
  openMenu,
} from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const SHOTS = path.join(os.tmpdir(), "task571-shots");
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const ZIP_DIR = path.join(os.tmpdir(), "task571-zips");
const SCENE_DIR = path.join(os.tmpdir(), "task571-scenes");

function log571(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK571[${name}] ` + JSON.stringify(data));
}
const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

async function shot(page: Page, name: string): Promise<void> {
  fs.mkdirSync(SHOTS, { recursive: true });
  await page.screenshot({ path: path.join(SHOTS, `${name}.png`) });
  log571("shot", { name: path.join(SHOTS, `${name}.png`) });
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

// ── Flat witness scene (identical bytes for GUI zip + play-scene) ────

function comp(type_id: string, values: Record<string, unknown>) {
  return { type_id, values };
}
function entity(
  id: string,
  name: string,
  x: number,
  extra: Array<{ type_id: string; values: Record<string, unknown> }>,
  color: [number, number, number],
) {
  return {
    id,
    local_id: id,
    name,
    components: [
      comp("editor.Name", { name }),
      comp("editor.Transform2D", {
        translation: { x, y: 0 },
        rotation: 0,
        scale: { x: 1, y: 1 },
      }),
      comp("editor.Sprite2D", {
        anchor: "Center",
        color: { r: color[0], g: color[1], b: color[2], a: 1 },
      }),
      comp("editor.Visible", { visible: true }),
      ...extra,
    ],
  };
}

/** Win scene: guardian parked beyond the goal. Lose scene: guardian
 *  stands in the lane before the third seed and the goal. */
function flatSceneJson(enemyX: number): string {
  const doc = {
    version: "0.1",
    scene_id: "flat571",
    name: "flat571",
    entities: [
      entity(
        "player",
        "Player",
        -200,
        [
          comp("game.PlayerController", {
            speed: 200,
            jump_force: 400,
          }),
        ],
        [0.3, 0.9, 0.3],
      ),
      entity("seed1", "Pickup", -100, [], [1, 0.85, 0.15]),
      entity("seed2", "Pickup", 0, [], [1, 0.85, 0.15]),
      entity("seed3", "Pickup", 100, [], [1, 0.85, 0.15]),
      entity(
        "guardian",
        "Enemy",
        enemyX,
        [
          comp("game.EnemyPatrol", {
            speed: 0,
            patrol_range: 10,
          }),
        ],
        [1, 0.4, 0.4],
      ),
      entity("goal", "Goal", 200, [], [0.45, 0.65, 1]),
    ],
    animation_clips: [],
  };
  return JSON.stringify(doc, null, 2) + "\n";
}

function locatePlayScene(): string {
  if (process.env.PLAY_SCENE) return process.env.PLAY_SCENE;
  for (const profile of ["debug", "release"]) {
    const p = path.join(REPO, "target", profile, "play-scene");
    if (fs.existsSync(p)) return p;
  }
  throw new Error(
    "play-scene binary not found; build with `bld rust cargo build -p editor-bevy --bin play-scene` or set PLAY_SCENE",
  );
}

/** Parity witness: play the identical scene bytes through the
 *  `play-scene` product binary with a held-right script. */
function witnessPlayScene(sceneJson: string, label: string): string {
  fs.mkdirSync(SCENE_DIR, { recursive: true });
  const file = path.join(SCENE_DIR, `${label}.scene.json`);
  fs.writeFileSync(file, sceneJson);
  const bin = locatePlayScene();
  const inputs = Array.from({ length: 600 }, () => "R").join(",");
  const r = spawnSync(bin, ["--scene", file, "--inputs", inputs], {
    encoding: "utf8",
  });
  const line = (r.stdout ?? "").trim().split("\n").pop() ?? "";
  const m = line.match(/outcome=(\S+) score=(\d+)\/(\d+)/);
  log571("play-scene-witness", {
    label,
    status: r.status,
    line,
    sha256: sha256(sceneJson),
  });
  if (!m) {
    throw new Error(`play-scene witness produced no RESULT line: ${line} stderr=${r.stderr ?? ""}`);
  }
  return m[1];
}

// ── Deterministic STORE zip (same container as TASK-523/559) ─────────

const CRC_TABLE = (() => {
  const t = new Uint32Array(256);
  for (let n = 0; n < 256; n++) {
    let c = n;
    for (let k = 0; k < 8; k++) c = c & 1 ? 0xedb88320 ^ (c >>> 1) : c >>> 1;
    t[n] = c;
  }
  return t;
})();
function crc32(data: Buffer): number {
  let c = 0xffffffff;
  for (const b of data) c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  return (c ^ 0xffffffff) >>> 0;
}
function buildStoreZip(files: Array<{ path: string; data: Buffer }>): Buffer {
  const sorted = [...files].sort((a, b) => (a.path < b.path ? -1 : 1));
  const body: Buffer[] = [];
  const central: Buffer[] = [];
  let offset = 0;
  for (const f of sorted) {
    const name = Buffer.from(f.path, "utf8");
    const crc = crc32(f.data);
    const local = Buffer.alloc(30);
    local.writeUInt32LE(0x04034b50, 0);
    local.writeUInt16LE(20, 4);
    local.writeUInt16LE(0x0800, 6);
    local.writeUInt16LE(0, 8);
    local.writeUInt16LE(0, 10);
    local.writeUInt32LE(0x21, 12);
    local.writeUInt32LE(crc, 14);
    local.writeUInt32LE(f.data.length, 18);
    local.writeUInt32LE(f.data.length, 22);
    local.writeUInt16LE(name.length, 26);
    body.push(local, name, f.data);
    const cen = Buffer.alloc(46);
    cen.writeUInt32LE(0x02014b50, 0);
    cen.writeUInt16LE(20, 4);
    cen.writeUInt16LE(20, 6);
    cen.writeUInt16LE(0x0800, 8);
    cen.writeUInt16LE(0, 10);
    cen.writeUInt16LE(0, 12);
    cen.writeUInt16LE(0x21, 14);
    cen.writeUInt32LE(crc, 16);
    cen.writeUInt32LE(f.data.length, 20);
    cen.writeUInt32LE(f.data.length, 24);
    cen.writeUInt16LE(name.length, 28);
    cen.writeUInt32LE(offset, 42);
    central.push(cen, name);
    offset += local.length + name.length + f.data.length;
  }
  const cenSize = central.reduce((n, b) => n + b.length, 0);
  const end = Buffer.alloc(22);
  end.writeUInt32LE(0x06054b50, 0);
  end.writeUInt16LE(sorted.length, 8);
  end.writeUInt16LE(sorted.length, 10);
  end.writeUInt32LE(cenSize, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...body, ...central, end]);
}

function backupZip(sceneJson: string, label: string): string {
  fs.mkdirSync(ZIP_DIR, { recursive: true });
  const files = [
    {
      path: "scenes/flat571.scene.json",
      data: Buffer.from(sceneJson, "utf8"),
    },
    {
      path: "project.json",
      data: Buffer.from(
        JSON.stringify(
          {
            version: "0.1",
            name: `flat571-${label}`,
            scenes: ["flat571"],
            schemas: [],
            active_scene: "flat571",
            scene_assets: [],
            worlds: [],
            active_world: null,
          },
          null,
          2,
        ) + "\n",
        "utf8",
      ),
    },
  ];
  const manifest = {
    format: "bevy2d-project-backup",
    version: 1,
    files: files.map((f) => ({
      path: f.path,
      bytes: f.data.length,
      sha256: sha256(f.data),
    })),
    codeDraft: null,
    excluded: [],
  };
  files.push({
    path: "backup-manifest.json",
    data: Buffer.from(JSON.stringify(manifest, null, 2) + "\n", "utf8"),
  });
  const out = path.join(ZIP_DIR, `${label}.zip`);
  fs.writeFileSync(out, buildStoreZip(files));
  log571("zip-built", { label, out, sha256: sha256(fs.readFileSync(out)) });
  return out;
}

async function importBackupViaGui(page: Page, zipPath: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  const chooserPromise = page.waitForEvent("filechooser", { timeout: 15_000 });
  await dropdown.locator('[data-testid="import-project-backup-btn"]').click();
  const chooser = await chooserPromise;
  await chooser.setFiles(zipPath);
  // A dirty-destination confirm may appear; it races the import
  // completion, so poll for either the dialog or the loaded scene
  // (same handling as TASK-559).
  const confirm = page.locator('[data-testid="confirm-dialog-confirm-btn"]');
  for (let i = 0; i < 16; i++) {
    if (await confirm.isVisible().catch(() => false)) {
      log571("import-confirm-shown", { afterMs: i * 500 });
      await confirm.click();
      break;
    }
    if (((await snapshot(page))?.entities ?? []).length === 6) break;
    await page.waitForTimeout(500);
  }
  await expect
    .poll(
      async () => ((await snapshot(page))?.entities ?? []).length,
      { timeout: 60_000, message: "imported flat scene shows 6 entities" },
    )
    .toBe(6);
}

// ── Play driving (real keyboard, HUD reads only) ─────────────────────

async function focusCanvas(page: Page): Promise<void> {
  const canvas = page.locator("canvas").first();
  const box = await canvas.boundingBox();
  if (box) {
    await page.mouse.click(box.x + box.width / 2, box.y + box.height / 2);
  }
}

async function startPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="play-btn"]').click();
  await expect(page.locator('[data-testid="game-overlay"]')).toBeVisible({
    timeout: 20_000,
  });
  await page.waitForTimeout(1200);
  await focusCanvas(page);
}

async function stopPlay(page: Page): Promise<void> {
  await page.locator('[data-testid="stop-btn"]').first().click();
  await expect(page.locator('[data-testid="play-btn"]')).toBeVisible({
    timeout: 20_000,
  });
  await page.waitForTimeout(800);
}

interface Hud {
  outcome: string;
  text: string;
}

async function pollHud(page: Page): Promise<Hud> {
  const el = page.locator('[data-testid="game-overlay-match"]');
  const text = (await el.textContent().catch(() => "")) ?? "";
  const outcome =
    (await el.getAttribute("data-outcome").catch(() => null)) ?? "missing";
  return { outcome, text: text.trim() };
}

/** Hold ArrowRight in pulses until the HUD reports a terminal
 *  outcome (or `untilScore` is reached). Returns the last HUD read. */
async function driveRightUntil(
  page: Page,
  opts: { terminal: boolean; minScore?: number; timeoutMs?: number },
): Promise<Hud> {
  const timeoutMs = opts.timeoutMs ?? 90_000;
  const start = Date.now();
  let hud = await pollHud(page);
  while (Date.now() - start < timeoutMs) {
    if (opts.terminal && hud.outcome !== "playing" && hud.outcome !== "missing") {
      break;
    }
    if (
      opts.minScore != null &&
      Number(hud.text.split("/")[0]) >= opts.minScore
    ) {
      break;
    }
    await page.keyboard.down("ArrowRight");
    await page.waitForTimeout(300);
    await page.keyboard.up("ArrowRight");
    await page.waitForTimeout(250);
    hud = await pollHud(page);
  }
  try {
    await page.keyboard.up("ArrowRight");
  } catch {
    /* already up */
  }
  log571("drive-right", { hud, elapsedMs: Date.now() - start });
  return hud;
}

async function openImportedScene(
  page: Page,
  sceneJson: string,
  label: string,
): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await dismissOnboardingIfVisible(page);
  await importBackupViaGui(page, backupZip(sceneJson, label));
  await page.waitForTimeout(1000);
}

test.describe("TASK-571 Play match surface + restart + parity", () => {
  test("win is observable in Play HUD, Stop->Play respawns with seeds restored, play-scene agrees", async ({
    page,
  }) => {
    test.setTimeout(1_500_000);
    const sceneJson = flatSceneJson(420);
    const witness = witnessPlayScene(sceneJson, "win");
    expect(witness, "play-scene witness on the win scene").toBe("win");

    await openImportedScene(page, sceneJson, "win");
    await startPlay(page);

    // Fresh match on Play enter: HUD already shows the reset tuple.
    const fresh = await pollHud(page);
    log571("hud-fresh", { fresh });
    expect(fresh.outcome, "Play enter resets outcome to playing").toBe(
      "playing",
    );
    expect(fresh.text, "Play enter captures 3 seeds, score 0").toBe("0/3");

    const end = await driveRightUntil(page, { terminal: true });
    await shot(page, "01-win-hud");
    log571("hud-win", { end });
    expect(end.outcome, "GUI terminal outcome").toBe("win");
    expect(end.outcome).toBe(witness);
    const banner = page.locator('[data-testid="game-overlay-outcome"]');
    await expect(banner).toBeVisible({ timeout: 10_000 });
    await expect(banner).toHaveAttribute("data-outcome", "win");
    await expect(banner).toContainText(/Victory/);
    await expect(banner).toContainText("3/3");

    // Stop -> Play: respawn at authored spawn, seeds restored.
    await stopPlay(page);
    await startPlay(page);
    await expect
      .poll(async () => (await pollHud(page)).text, {
        timeout: 30_000,
        message: "Stop->Play restores the seed count to 0/3 playing",
      })
      .toBe("0/3");
    const respawned = await pollHud(page);
    expect(respawned.outcome).toBe("playing");
    await shot(page, "02-respawn-fresh");

    // Walking right from spawn collects the first (restored) seed.
    const recollected = await driveRightUntil(page, {
      terminal: false,
      minScore: 1,
      timeoutMs: 60_000,
    });
    await shot(page, "03-respawn-recollect");
    log571("hud-recollect", { recollected });
    expect(
      Number(recollected.text.split("/")[0]),
      "first seed collectable again after Stop->Play (respawned)",
    ).toBeGreaterThanOrEqual(1);
    expect(recollected.outcome).toBe("playing");

    await stopPlay(page);
  });

  test("guardian contact is observable as lose_enemy in Play HUD, play-scene agrees", async ({
    page,
  }) => {
    test.setTimeout(1_500_000);
    const sceneJson = flatSceneJson(80);
    const witness = witnessPlayScene(sceneJson, "lose");
    expect(witness, "play-scene witness on the lose scene").toBe(
      "lose_enemy",
    );

    await openImportedScene(page, sceneJson, "lose");
    await startPlay(page);
    const fresh = await pollHud(page);
    expect(fresh.text, "Play enter captures 3 seeds").toBe("0/3");

    const end = await driveRightUntil(page, { terminal: true });
    await shot(page, "04-lose-hud");
    log571("hud-lose", { end });
    expect(end.outcome, "GUI terminal outcome").toBe("lose_enemy");
    expect(end.outcome).toBe(witness);
    const banner = page.locator('[data-testid="game-overlay-outcome"]');
    await expect(banner).toBeVisible({ timeout: 10_000 });
    await expect(banner).toHaveAttribute("data-outcome", "lose_enemy");
    await expect(banner).toContainText(/Defeat/);

    await stopPlay(page);
  });
});

