/**
 * task369-playground-replay — TASK-369 real-browser proof.
 *
 * The shared replay core (`crate::playtest` over
 * gameplay-runtime/bevy) now compiles for wasm32 behind the
 * `playground_playtest_*` bridge exports (TASK-368 pattern).
 * This spec proves, in a real Chromium against the rebuilt WASM:
 *
 * 1. Bridge direct: the intact recorded fixture
 *    (`tests/fixtures/task369-reference-replay.json`, recorded
 *    from the reference Lab world by the native recorder)
 *    verifies clean; the seeded-tamper variant (tick 1 input
 *    flipped — the same tamper the Rust tests pin) diverges at
 *    tick 1 and diagnoses by document StableId (`ent-player`),
 *    with ranked hypotheses and a typed correction refusal;
 *    recorded-side inspect returns header/tick data; malformed
 *    JSON throws the typed `{code, message}` object.
 * 2. Visor: the PlaygroundPanel playtest step (paste replay +
 *    propose-correction) renders those real bridge results in
 *    the TASK-354 sections — `pg-step-divergence-*` leading with
 *    the StableId, `pg-step-hypotheses-*`, `pg-step-correction-*`
 *    — with no stubbed data.
 *
 * Config: playwright.task369.config.ts (port 53169).
 * Run: npx playwright test --config=playwright.task369.config.ts --workers=1
 */

import { expect, test, type Page } from "@playwright/test";
import * as fs from "node:fs";
import * as path from "node:path";
import { waitForEditorReady } from "./helpers/waitForEditorReady";

const WASM_LOAD_TIMEOUT = 120_000;

function log369(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK369[${name}] ` + JSON.stringify(data));
}

function fixtureReplayText(): string {
  return fs.readFileSync(
    path.join(process.cwd(), "tests/fixtures/task369-reference-replay.json"),
    "utf8",
  );
}

/** Seeded divergence: flip tick 1's recorded input RIGHT → LEFT
 * (the exact tamper `tests/playtest.rs` pins natively). The
 * document stays a real recording; only the input line moves. */
function tamperedReplayText(): string {
  const replay = JSON.parse(fixtureReplayText()) as {
    ticks: Array<{ input: { left: boolean; right: boolean; jump: boolean } }>;
  };
  replay.ticks[1].input = { left: true, right: false, jump: false };
  return JSON.stringify(replay);
}

/** Open document carrying the reference world's Player entity
 * (unique name → resolves to StableId `ent-player`), shaped
 * exactly like the Rust graphic-lane test document. */
const PLAYER_SCENE = {
  version: "0.1",
  scene_id: "task369-scene",
  name: "TASK369 Scene",
  entities: [
    {
      id: "ent-player",
      name: "Player",
      components: [
        {
          type_id: "editor.Transform2D",
          values: { translation: { x: 0, y: 26 } },
        },
        {
          type_id: "game.PlayerController",
          values: { speed: 200, jump_force: 400 },
        },
      ],
    },
  ],
};

async function bootToEditor(page: Page): Promise<void> {
  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: 60_000,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await page.waitForFunction(
    () =>
      typeof (window as any).__editorTest__.playground_run_graphic === "function" &&
      typeof (window as any).__editorTest__.playground_playtest_verify === "function" &&
      typeof (window as any).__editorTest__.playground_playtest_contrast === "function" &&
      typeof (window as any).__editorTest__.playground_playtest_inspect === "function" &&
      typeof (window as any).__editorTest__.playground_playtest_diagnose === "function" &&
      typeof (window as any).__editorTest__.load_scene_json === "function",
    { timeout: WASM_LOAD_TIMEOUT },
  );
  await page.waitForTimeout(1000);
}

test.describe("Replay bridge + visor (TASK-369)", () => {
  test("bridge verify/inspect/diagnose and panel visor over a real replay", async ({
    page,
  }) => {
    test.setTimeout(600_000);
    await bootToEditor(page);
    await page.evaluate((scene) => {
      (window as any).__editorTest__.load_scene_json(JSON.stringify(scene));
    }, PLAYER_SCENE);

    const intact = fixtureReplayText();
    const tampered = tamperedReplayText();

    // ── 1. Direct bridge: intact recording verifies clean. ──
    const verified = await page.evaluate((replayJson) => {
      const raw = (window as any).__editorTest__.playground_playtest_verify(replayJson, null);
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, intact);
    log369("verify-intact", { outcome: verified?.outcome });
    expect(verified.outcome).toBe("verified");
    expect(verified.ticks_verified).toBe(3);

    // ── 2. Direct bridge: tamper diverges and diagnoses by StableId. ──
    const diagnosed = await page.evaluate((replayJson) => {
      const raw = (window as any).__editorTest__.playground_playtest_diagnose(
        replayJson,
        null,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, tampered);
    log369("diagnose-tampered", {
      outcome: diagnosed?.outcome,
      tick: diagnosed?.first_divergent_tick,
      entity_id: diagnosed?.diagnosis?.observation?.entity_id,
    });
    expect(diagnosed.outcome).toBe("diverged");
    expect(diagnosed.first_divergent_tick).toBe(1);
    expect(diagnosed.diagnosis.observation.entity_id).toBe("ent-player");
    expect(diagnosed.diagnosis.observation.entity_name).toBe("Player");
    expect(diagnosed.diagnosis.observation.difference_kind).toBe("entity_axis");
    const hypotheses = diagnosed.diagnosis.hypotheses as Array<{
      kind: unknown;
      support: unknown;
      evidence: unknown;
    }>;
    expect(hypotheses.length).toBeGreaterThan(0);
    for (const h of hypotheses) {
      expect(typeof h.kind).toBe("string");
      expect(typeof h.support).toBe("string");
      expect(typeof h.evidence).toBe("string");
    }
    expect(diagnosed.diagnosis.correction.status).toBe("refused");
    expect(diagnosed.diagnosis.correction.code).toBe("insufficient_evidence");

    // ── 2b. TASK-634: contrast opens the same temporal window
    // the diagnosis report carries (GUI and Rust API alike):
    // tick/entity/field named, window ticks+statuses identical.
    const contrasted = await page.evaluate((replayJson) => {
      const raw = (window as any).__editorTest__.playground_playtest_contrast(
        replayJson,
        null,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, tampered);
    log369("contrast-tampered", {
      outcome: contrasted?.outcome,
      contrast: contrasted?.contrast,
      window: contrasted?.temporal_window?.map(
        (t: { tick: unknown; status: unknown }) => [t.tick, t.status],
      ),
    });
    expect(contrasted.outcome).toBe("diverged");
    expect(contrasted.contrast.layer).toBe("simulation");
    expect(contrasted.contrast.tick).toBe(1);
    expect(contrasted.contrast.entity_name).toBe("Player");
    expect(contrasted.contrast.field).toBe("translation.x");
    expect(contrasted.verification_layers.package.status).toBe("passed");
    expect(contrasted.verification_layers.simulation.status).toBe("diverged");
    expect(contrasted.verification_layers.interactive.status).toBe("not_run");
    const contrastWindow = (
      contrasted.temporal_window as Array<{ tick: unknown; status: unknown }>
    ).map((t) => [t.tick, t.status]);
    const reportWindow = (
      diagnosed.report.window as Array<{ tick: unknown; status: unknown }>
    ).map((t) => [t.tick, t.status]);
    expect(contrastWindow).toEqual(reportWindow);

    // ── 2c. TASK-634: unknown simulation-rules revision is a
    // package contrast at tick 0 — same envelope shape, no
    // tick reached, simulation layer not_run.
    const badRevision = JSON.parse(intact) as {
      header: Record<string, unknown>;
    };
    badRevision.header.simulation_rules_version = "sim-rules-v9-999hz";
    const incompatible = await page.evaluate((replayJson) => {
      const raw = (window as any).__editorTest__.playground_playtest_contrast(
        replayJson,
        null,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, JSON.stringify(badRevision));
    log369("contrast-bad-revision", {
      outcome: incompatible?.outcome,
      contrast: incompatible?.contrast,
    });
    expect(incompatible.outcome).toBe("incompatible");
    expect(incompatible.contrast.layer).toBe("package");
    expect(incompatible.contrast.tick).toBe(0);
    // `null` fields arrive as `undefined` through the
    // serde_wasm_bindgen map lane — either means "no entity".
    expect(incompatible.contrast.entity_name ?? null).toBeNull();
    expect(incompatible.contrast.field).toBe(
      "header.simulation_rules_version",
    );
    expect(incompatible.verification_layers.package.status).toBe("failed");
    expect(incompatible.verification_layers.simulation.status).toBe("not_run");
    expect(incompatible.verification_layers.interactive.status).toBe("not_run");
    for (const t of incompatible.temporal_window as Array<{
      status: unknown;
    }>) {
      expect(t.status).toBe("not_reached");
    }

    // ── 3. Direct bridge: recorded-side inspect. ──
    const inspected = await page.evaluate((replayJson) => {
      const raw = (window as any).__editorTest__.playground_playtest_inspect(
        replayJson,
        null,
        null,
      );
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    }, intact);
    expect(inspected.header.world_fingerprint).toBe("lab-scenario-world-v1");
    expect(inspected.tick_count).toBe(3);
    expect(inspected.recorded_tick.tick).toBe(2);

    // ── 4. Direct bridge: malformed JSON throws typed, never panics. ──
    const thrown = await page.evaluate(() => {
      try {
        (window as any).__editorTest__.playground_playtest_verify("{not json", null);
        return null;
      } catch (e) {
        return e instanceof Error ? e.message : String(e);
      }
    });
    expect(thrown).not.toBeNull();
    const typed = JSON.parse(thrown as string) as {
      code: unknown;
      message: unknown;
    };
    expect(typed.code).toBe("invalid_format");
    expect(typeof typed.message).toBe("string");

    // ── 5. Visor: panel playtest step renders the same real data. ──
    await page.getByTestId("bottom-dock-tab-playground").click();
    await expect(page.getByTestId("playground-panel")).toBeVisible({
      timeout: 30_000,
    });
    await page.getByTestId("pg-clear").click();
    await page.getByTestId("pg-replay").fill(tampered);
    await page
      .locator("label", { hasText: "Request a correction hypothesis on drift" })
      .click();
    await page.getByTestId("pg-add-playtest").click();
    await page.getByTestId("pg-run-flow").click();
    await expect(page.getByTestId("pg-report")).toContainText("completed", {
      timeout: 120_000,
    });
    const divergence = page.getByTestId("pg-step-divergence-0");
    await expect(divergence).toBeVisible({ timeout: 30_000 });
    await expect(divergence).toContainText("ent-player");
    await expect(divergence).toContainText("Tick: 1");
    // TASK-634: the visor opens the bounded temporal window
    // (same ticks the Rust contrast envelope carries).
    const window = page.getByTestId("pg-divergence-window-0");
    await expect(window).toBeVisible();
    await expect(window).toContainText("Tick 1: divergent");
    await expect(page.getByTestId("pg-step-hypotheses-0")).toBeVisible();
    await expect(page.getByTestId("pg-step-correction-0")).toContainText(
      "insufficient_evidence",
    );
    log369("visor", { rendered: true });
  });
});
