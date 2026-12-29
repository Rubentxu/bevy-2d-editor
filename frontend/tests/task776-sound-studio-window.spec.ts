/**
 * TASK-776 — diseñar y escuchar un efecto de recogida reproducible.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task776.config.ts):
 * - AC1: full-window Sonido studio; pick preset + seed, edit the ADSR
 *   envelope, play/stop a sample and link the result to a test pickup.
 * - AC2: exported WAV from the GUI (recipe/seed/envelope) matches the
 *   agent CLI `audio-render` byte for byte; channels, sample rate,
 *   sample count and fingerprint agree after WAV export. The Rust
 *   generator parity over the same recipe is proven in
 *   crates/editor-application/tests/audio_synth.rs.
 * - AC3: test pickup records the session tick and emits exactly once
 *   per epoch (duplicates ignored), restart opens a new epoch at tick 0
 *   and lets the pickup emit once again, and an absent output device is
 *   the typed `device_absent` limit — synthesis never claims listening.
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

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task776-scene",
  name: "Task776 Scene",
  entities: [
    {
      id: "sound-target",
      name: "Pickup",
      components: [
        { type_id: "editor.Name", values: { name: "Pickup" } },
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
    page.locator('[data-testid="hierarchy-entity-sound-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openSoundStudio(page: Page): Promise<void> {
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator('[data-testid="menu-item-sound-studio"]').click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    "sound",
  );
  await expect(page.locator('[data-testid="studio-title"]')).toContainText(
    "Sonido",
  );
  await expect(page.locator('[data-testid="sound-studio-panel"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
}

async function readSoundState(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.audio_studio_get();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return parsed?.state ?? null;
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
  ].filter(Boolean) as string[];
  for (const candidate of candidates) {
    if (fs.existsSync(candidate)) return candidate;
  }
  throw new Error(
    "editor-scene-cli binary not found; set EDITOR_SCENE_CLI or CARGO_TARGET_DIR",
  );
}

async function configureRecipe(page: Page): Promise<void> {
  await page.locator('[data-testid="sound-preset"]').selectOption("coin");
  await page.locator('[data-testid="sound-seed"]').fill("5692");
  await page.locator('[data-testid="sound-attack"]').fill("4");
  await page.locator('[data-testid="sound-decay"]').fill("40");
  await page.locator('[data-testid="sound-sustain"]').fill("0.6");
  await page.locator('[data-testid="sound-release"]').fill("90");
  await expect
    .poll(
      async () => {
        const state = await readSoundState(page);
        const recipe = state?.recipe ?? null;
        // Rust f32 sustain_level serializes as 0.6000000238418579 for the
        // edited 0.6; round to 6dp so the poll compares the edited value.
        return recipe
          ? { ...recipe, sustain_level: Number(recipe.sustain_level.toFixed(6)) }
          : null;
      },
      { timeout: 30_000 },
    )
    .toEqual({
      preset: "coin",
      seed: 5692,
      duration_ms: 320,
      attack_ms: 4,
      decay_ms: 40,
      sustain_level: 0.6,
      release_ms: 90,
    });
}

function fnv1a64Hex(bytes: Uint8Array): string {
  let hash = 0xcbf29ce484222325n;
  const prime = 0x100000001b3n;
  const mask = 0xffffffffffffffffn;
  for (const byte of bytes) {
    hash ^= BigInt(byte);
    hash = (hash * prime) & mask;
  }
  return hash.toString(16).padStart(16, "0");
}

test.describe("TASK-776 Sonido a ventana completa", () => {
  test("AC1: preset, seed, envelope, play/stop and test pickup linked to the result", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootEditor(page);
    await loadCustomScene(page);
    await openSoundStudio(page);

    await expect(page.locator('[data-testid="sound-preset"]')).toBeVisible();
    await configureRecipe(page);
    await expect(page.locator('[data-testid="sound-duration"]')).toContainText(
      "320 ms",
    );

    // Play enters the playing transport state; stop returns to stopped.
    await page.locator('[data-testid="sound-play"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.preview?.state ?? null, {
        timeout: 30_000,
      })
      .toBe("playing");
    await expect(
      page.locator('[data-testid="sound-preview-status"]'),
    ).toHaveAttribute("data-preview-state", "playing");
    await expect
      .poll(async () => (await readSoundState(page))?.preview?.state ?? null, {
        timeout: 30_000,
      })
      .toBe("playing");
    await page.locator('[data-testid="sound-stop"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.preview?.state ?? null, {
        timeout: 30_000,
      })
      .toBe("stopped");

    // Listening is never claimed from synthesis alone.
    const listening = await page
      .locator('[data-testid="sound-listening-status"]')
      .getAttribute("data-listening-verified");
    expect(listening).toBe("false");
    const stateAfterStop = await readSoundState(page);
    expect(stateAfterStop.listening.verified).toBe(false);
    expect(stateAfterStop.listening.status).toContain("NOT_RUN audible");

    // Link the recipe result to a test pickup at tick 2.
    await page.locator('[data-testid="sound-tick"]').click();
    await page.locator('[data-testid="sound-tick"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.tick ?? 0, {
        timeout: 30_000,
      })
      .toBe(2);
    const report = await readSoundState(page);
    expect(report.report.channels).toBe(1);
    expect(report.report.sample_rate_hz).toBe(22_050);
    expect(report.report.sample_count).toBe(7_056);
    await page.locator('[data-testid="sound-test-pickup"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.emission_count ?? 0, {
        timeout: 30_000,
      })
      .toBe(1);
    const emissionRow = page.locator('[data-testid="sound-emission-0"]');
    await expect(emissionRow).toHaveAttribute("data-tick", "2");
    await expect(emissionRow).toHaveAttribute("data-epoch", "0");
    await expect(emissionRow).toHaveAttribute(
      "data-fingerprint",
      report.report.fingerprint,
    );
    await expect(
      page.locator('[data-testid="sound-pickup-link"]'),
    ).toHaveAttribute("data-fingerprint", report.report.fingerprint);
    await expect(emissionRow).toHaveAttribute(
      "data-listening-verified",
      "false",
    );

    // Report panel mirrors the Rust summary.
    await expect(
      page.locator('[data-testid="sound-report-fingerprint"]'),
    ).toHaveText(report.report.fingerprint);
    await expect(
      page.locator('[data-testid="sound-report-channels"]'),
    ).toHaveText("1");
    await expect(
      page.locator('[data-testid="sound-report-samples"]'),
    ).toHaveText("7056");
    await expect(
      page.locator('[data-testid="sound-report-rate"]'),
    ).toContainText("22050 Hz");
    expect(pageErrors, "no page errors in the AC1 journey").toEqual([]);
  });

  test("AC2: GUI exported WAV and agent CLI produce the same PCM (channels, rate, samples, fingerprint)", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    const dir = fs.mkdtempSync(path.join(os.tmpdir(), "t776-cli-"));
    try {
      await bootEditor(page);
      await loadCustomScene(page);
      await openSoundStudio(page);
      await configureRecipe(page);

      const state = await readSoundState(page);
      const report = state.report;
      const downloadPromise = page.waitForEvent("download", {
        timeout: 30_000,
      });
      await page.locator('[data-testid="sound-export"]').click();
      const download = await downloadPromise;
      const guiWavPath = path.join(dir, "gui.wav");
      await download.saveAs(guiWavPath);
      const guiWav = fs.readFileSync(guiWavPath);

      // The exported artifact itself carries the reported fingerprint.
      expect(fnv1a64Hex(new Uint8Array(guiWav))).toBe(report.fingerprint);
      // Canonical PCM16 mono RIFF/WAVE header.
      expect(guiWav.subarray(0, 4).toString("ascii")).toBe("RIFF");
      expect(guiWav.subarray(8, 12).toString("ascii")).toBe("WAVE");
      expect(guiWav.readUInt16LE(22)).toBe(1);
      expect(guiWav.readUInt32LE(24)).toBe(22_050);
      expect(guiWav.readUInt16LE(34)).toBe(16);
      expect((guiWav.length - 44) / 2).toBe(report.sample_count);

      // Agent lane: editor-scene-cli audio-render with the same recipe.
      const cli = resolveSceneCli();
      const cliWavPath = path.join(dir, "agent.wav");
      const r = spawnSync(
        cli,
        [
          "audio-render",
          "--preset",
          "coin",
          "--seed",
          "5692",
          "--attack-ms",
          "4",
          "--decay-ms",
          "40",
          "--sustain-level",
          "0.6",
          "--release-ms",
          "90",
          "--out",
          cliWavPath,
        ],
        { encoding: "utf8", timeout: 60_000 },
      );
      expect(
        r.status,
        `editor-scene-cli audio-render failed: ${r.stderr}`,
      ).toBe(0);
      const env = JSON.parse((r.stdout ?? "").trim().split("\n").pop()!);
      expect(env.ok).toBe(true);
      expect(env.command).toBe("audio-render");
      expect(env.channels).toBe(report.channels);
      expect(env.sample_rate_hz).toBe(report.sample_rate_hz);
      expect(env.samples).toBe(report.sample_count);
      expect(env.fingerprint).toBe(report.fingerprint);

      const cliWav = fs.readFileSync(cliWavPath);
      expect(cliWav.equals(guiWav), "agent CLI WAV == GUI exported WAV").toBe(
        true,
      );
      expect(fnv1a64Hex(new Uint8Array(cliWav))).toBe(env.fingerprint);

      // A different seed still reports the same shape but a distinct
      // fingerprint (except declared seed-independent pure tones); the
      // noise preset proves seed sensitivity through the same agent path.
      const noiseA = spawnSync(
        cli,
        ["audio-render", "--preset", "explosion", "--seed", "1"],
        { encoding: "utf8", timeout: 60_000 },
      );
      const noiseB = spawnSync(
        cli,
        ["audio-render", "--preset", "explosion", "--seed", "2"],
        { encoding: "utf8", timeout: 60_000 },
      );
      expect(noiseA.status).toBe(0);
      expect(noiseB.status).toBe(0);
      const envA = JSON.parse(noiseA.stdout.trim().split("\n").pop()!);
      const envB = JSON.parse(noiseB.stdout.trim().split("\n").pop()!);
      expect(envA.fingerprint).not.toBe(envB.fingerprint);
      expect(envA.channels).toBe(1);
      expect(envA.sample_rate_hz).toBe(22_050);
      expect(envA.samples).toBe(17_640);
      expect(pageErrors, "no page errors in the AC2 journey").toEqual([]);
    } finally {
      fs.rmSync(dir, { recursive: true, force: true });
    }
  });

  test("AC3: test pickup emits once at its tick, restart opens a new epoch, absent device is a typed limit", async ({
    page,
  }) => {
    test.setTimeout(240_000);
    // Simulate an absent host output device: no Web Audio constructor.
    await page.addInitScript(() => {
      Object.defineProperty(window, "AudioContext", {
        value: undefined,
        configurable: true,
      });
      Object.defineProperty(window, "webkitAudioContext", {
        value: undefined,
        configurable: true,
      });
    });
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));
    await bootEditor(page);
    await loadCustomScene(page);
    await openSoundStudio(page);
    await configureRecipe(page);

    // Absent device is typed on the studio state and reported in the UI.
    await expect
      .poll(async () => (await readSoundState(page))?.output ?? null, {
        timeout: 30_000,
      })
      .toBe("device_absent");
    await expect(
      page.locator('[data-testid="sound-output-status"]'),
    ).toHaveAttribute("data-output", "device_absent");
    await expect(page.locator('[data-testid="sound-limit"]')).toContainText(
      "device_absent",
    );

    // Play on an absent device is not success: typed device_absent
    // outcome, preview remains stopped, listening unverified.
    await page.locator('[data-testid="sound-play"]').click();
    await expect(
      page.locator('[data-testid="sound-preview-outcome"]'),
    ).toHaveAttribute("data-outcome", "device_absent");
    await expect(
      page.locator('[data-testid="sound-preview-status"]'),
    ).toHaveAttribute("data-preview-state", "stopped");
    const afterPlay = await readSoundState(page);
    expect(afterPlay.preview.state).toBe("stopped");
    expect(afterPlay.listening.verified).toBe(false);

    // Pickup at tick 2 emits once; the duplicate request records nothing.
    await page.locator('[data-testid="sound-tick"]').click();
    await page.locator('[data-testid="sound-tick"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.tick ?? 0, {
        timeout: 30_000,
      })
      .toBe(2);
    await page.locator('[data-testid="sound-test-pickup"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.emission_count ?? 0, {
        timeout: 30_000,
      })
      .toBe(1);
    await expect(page.locator('[data-testid="sound-notice"]')).toContainText(
      "tick 2",
    );
    const firstRow = page.locator('[data-testid="sound-emission-0"]');
    await expect(firstRow).toHaveAttribute("data-tick", "2");
    await expect(firstRow).toHaveAttribute("data-epoch", "0");
    await expect(firstRow).toHaveAttribute("data-audible", "false");
    await expect(firstRow).toHaveAttribute("data-listening-verified", "false");
    await expect(firstRow).toContainText("device_absent");
    await expect(firstRow).toContainText("escucha verificado=false");

    await page.locator('[data-testid="sound-test-pickup"]').click();
    await expect(page.locator('[data-testid="sound-notice"]')).toContainText(
      "duplicada ignorada",
    );
    await expect
      .poll(async () => (await readSoundState(page))?.emission_count ?? 0, {
        timeout: 30_000,
      })
      .toBe(1);
    await expect(
      page.locator('[data-testid="sound-emission-0"]'),
    ).toBeVisible();
    await expect(page.locator('[data-testid="sound-emission-1"]')).toHaveCount(
      0,
    );

    // Restart: new epoch, tick 0, preview stopped; pickup emits once again.
    await page.locator('[data-testid="sound-restart"]').click();
    await expect
      .poll(
        async () => {
          const state = await readSoundState(page);
          return state ? { epoch: state.epoch, tick: state.tick } : null;
        },
        { timeout: 30_000 },
      )
      .toEqual({ epoch: 1, tick: 0 });
    await expect(
      page.locator('[data-testid="sound-preview-status"]'),
    ).toHaveAttribute("data-preview-state", "stopped");
    await page.locator('[data-testid="sound-tick"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.tick ?? 0, {
        timeout: 30_000,
      })
      .toBe(1);
    await page.locator('[data-testid="sound-test-pickup"]').click();
    await expect
      .poll(async () => (await readSoundState(page))?.emission_count ?? 0, {
        timeout: 30_000,
      })
      .toBe(2);
    const secondRow = page.locator('[data-testid="sound-emission-1"]');
    await expect(secondRow).toHaveAttribute("data-tick", "1");
    await expect(secondRow).toHaveAttribute("data-epoch", "1");
    const finalState = await readSoundState(page);
    for (const epoch of [0, 1]) {
      expect(
        finalState.emissions.filter((e: any) => e.epoch === epoch).length,
        `one emission recorded in epoch ${epoch}`,
      ).toBe(1);
    }
    // No emission or state ever claims listening was verified.
    expect(
      finalState.emissions.every((e: any) => e.listening_verified === false),
    ).toBe(true);
    expect(pageErrors, "no page errors in the AC3 journey").toEqual([]);
  });
});
