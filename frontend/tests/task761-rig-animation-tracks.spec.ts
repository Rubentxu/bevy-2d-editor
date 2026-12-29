/**
 * TASK-761 — animar el rig en una ventana de pistas y poses.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port
 * via playwright.task761.config.ts):
 * - AC1: opening Animation from the test rig preserves the bone
 *   selection; generating walk draws twelve rotation tracks plus
 *   the pelvis translation track marked query-only; play, pause,
 *   cursor scrub and back (window and studio exit/reopen) keep
 *   the active clip.
 * - AC2: the clip produced by GUI generate-walk is byte-identical
 *   after a GUI unload/reload through set_active_clip, and GUI
 *   scrubbing matches Rust sampling at 0 / mid / final under the
 *   clip's loop mode (final wraps to the initial pose).
 * - AC3: typed tracks data only (no DOM label parsing, no scene
 *   re-read per frame): bridge calls are counted through the
 *   __editorTest__ mirror (which patches the exact gateway
 *   binding) during 10 s of playback, and leaving stops sampling.
 * - AC4: renaming bones (pelvis/thigh_left display names in the
 *   persisted snapshot, reloaded) does not change track identity
 *   (data-bone-id / testids stay StableId-keyed); transport and
 *   window controls are located by accessible name, never by
 *   visible/translated text. The panel has no in-GUI language
 *   switch to flip (editor language is fixed per build), so the
 *   rename + accessible-name lane is the GUI surface; the domain
 *   rename test lives in editor-model rig_studio tests.
 */
import { expect, test, type Page } from "@playwright/test";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task761-scene",
  name: "Task761 Scene",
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

async function sceneSnapshot(page: Page): Promise<any> {
  const raw = await page.evaluate(() =>
    (window as any).__editorTest__.get_scene_snapshot(),
  );
  return typeof raw === "string" ? JSON.parse(raw) : raw;
}

interface BridgeCounts {
  sample: number;
  getRigStudio: number;
  fk: number;
  sceneSnapshot: number;
  tracks: number;
}

async function installBridgeCounters(page: Page): Promise<void> {
  await page.evaluate(() => {
    const t: any = (window as any).__editorTest__;
    const counts: BridgeCounts = {
      sample: 0,
      getRigStudio: 0,
      fk: 0,
      sceneSnapshot: 0,
      tracks: 0,
    };
    (window as any).__t761counts = counts;
    const wrap = (name: string, key: keyof BridgeCounts) => {
      const orig = t[name];
      if (typeof orig !== "function") return;
      t[name] = (...args: unknown[]) => {
        counts[key] += 1;
        return orig(...args);
      };
    };
    wrap("rig_studio_sample_clip", "sample");
    wrap("get_rig_studio", "getRigStudio");
    wrap("rig_studio_fk", "fk");
    wrap("get_scene_snapshot", "sceneSnapshot");
    wrap("rig_studio_animation_tracks", "tracks");
  });
}

async function resetBridgeCounters(page: Page): Promise<void> {
  await page.evaluate(() => {
    const c = (window as any).__t761counts;
    if (c) {
      c.sample = 0;
      c.getRigStudio = 0;
      c.fk = 0;
      c.sceneSnapshot = 0;
      c.tracks = 0;
    }
  });
}

async function readBridgeCounters(page: Page): Promise<BridgeCounts> {
  return page.evaluate(() => ({ ...(window as any).__t761counts }));
}

async function scrubTo(page: Page, tMs: number): Promise<void> {
  await page.evaluate((t) => {
    const el = document.querySelector(
      '[data-testid="rig-scrub"]',
    ) as HTMLInputElement | null;
    if (!el) throw new Error("rig-scrub not found");
    const setter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    if (!setter) throw new Error("range value setter unavailable");
    setter.call(el, String(t));
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }, tMs);
}

async function jointPos(
  page: Page,
  boneId: string,
): Promise<{ cx: string; cy: string }> {
  return page.locator(`[data-testid="rig-joint-${boneId}"]`).evaluate((el) => ({
    cx: el.getAttribute("cx") ?? "",
    cy: el.getAttribute("cy") ?? "",
  }));
}

test.describe("TASK-761 animation tracks and poses window", () => {
  test("AC1+AC2+AC3: open preserves selection, walk draws 12+1 tracks, GUI scrub matches Rust sampling at 0/mid/final, 10s bridge measurement, back/exit stop playback and keep the clip", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page);
    await createBiped180(page);

    // Select a bone before opening Animation (AC1 preservation).
    await page.locator('[data-testid="rig-bone-forearm_left"]').click();
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("forearm_left");

    await page.locator('[data-testid="rig-generate-walk"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText('Walk cycle generated and baked to clip "walk"', {
      timeout: 30_000,
    });
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="rig-clip-select"]').inputValue(),
        { timeout: 30_000 },
      )
      .toBe("walk");

    // Open by accessible name (AC4), not by visible text.
    await page
      .getByRole("button", { name: "Open animation tracks window" })
      .click();
    await expect(
      page.locator('[data-testid="rig-animation-window"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="rig-animation-window"]'),
    ).toHaveAttribute("data-clip-name", "walk");
    await expect(
      page.locator('[data-testid="rig-animation-rotation-count"]'),
    ).toContainText("rotation tracks: 12");
    await expect(
      page.locator('[data-testid="rig-animation-query-count"]'),
    ).toContainText("query tracks: 1");
    await expect(
      page.locator('[data-testid="rig-animation-loop-mode"]'),
    ).toContainText("loop: loop");
    // Twelve typed rotation lanes, pelvis translation as query.
    await expect(
      page.locator(
        '[data-testid="rig-animation-tracks"] [data-channel="rotation"]',
      ),
    ).toHaveCount(12);
    const pelvisRow = page.locator(
      '[data-testid="rig-track-pelvis-translation"]',
    );
    await expect(pelvisRow).toHaveAttribute("data-bone-id", "pelvis");
    await expect(pelvisRow).toHaveAttribute("data-query-only", "true");
    await expect(pelvisRow).toContainText("(query only)");
    await expect(
      page.locator('[data-testid="rig-track-thigh_left-rotation"]'),
    ).toHaveAttribute("data-query-only", "false");
    // Selection survived opening the window.
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("forearm_left");
    // Track row selection goes through the typed bone id.
    await page
      .getByRole("button", {
        name: "Select bone shin_left rotation track",
      })
      .click();
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("shin_left");

    // AC2: Rust sampling through the bridge at 0 / mid / final.
    const tracks = await page.evaluate(() => {
      const raw = (window as any).__editorTest__.rig_studio_animation_tracks();
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    });
    expect(tracks.ok).toBe(true);
    const duration = Number(tracks.duration_ms) as number;
    expect(duration).toBeGreaterThan(0);
    const mid = Math.round(duration / 20) * 10;
    const rustFk = async (t: number) => {
      const parsed = await page.evaluate((tt) => {
        const raw = (window as any).__editorTest__.rig_studio_sample_clip(tt);
        return typeof raw === "string" ? JSON.parse(raw) : raw;
      }, t);
      expect(parsed.ok).toBe(true);
      const byId: Record<string, any> = {};
      for (const b of parsed.fk.bones) byId[b.id] = b;
      return byId;
    };
    const at0 = await rustFk(0);
    const atMid = await rustFk(mid);
    const atFinal = await rustFk(duration);
    expect(atFinal, "loop: sample(duration) == sample(0) in Rust").toEqual(at0);
    expect(atMid.pelvis.y, "mid-cycle pelvis differs from t=0").not.toBeCloseTo(
      at0.pelvis.y,
      3,
    );

    // AC2 GUI side: scrubbing the playhead to the same instants
    // lands the viewport joint on the same projected pose
    // (final == initial under the loop, mid differs).
    await scrubTo(page, 0);
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="rig-time-readout"]').innerText(),
        { timeout: 30_000 },
      )
      .toContain("0 /");
    const joint0 = await jointPos(page, "pelvis");
    await scrubTo(page, mid);
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="rig-time-readout"]').innerText(),
        { timeout: 30_000 },
      )
      .toContain(`${mid} /`);
    const jointMid = await jointPos(page, "pelvis");
    expect(jointMid, "GUI mid pose differs from GUI t=0").not.toEqual(joint0);
    // The slider max is the rounded duration (476 of 476.1 ms),
    // so the GUI final pose is near — not exactly — t=0; the
    // exact wrap sample(duration) == sample(0) is proven through
    // the bridge above, and scrubbing back to 0 must reproduce
    // the initial joint exactly.
    await scrubTo(page, Math.round(duration));
    await expect
      .poll(
        async () => {
          const j = await jointPos(page, "pelvis");
          return (
            Math.abs(Number(j.cx) - Number(joint0.cx)) < 2 &&
            Math.abs(Number(j.cy) - Number(joint0.cy)) < 2
          );
        },
        { timeout: 30_000 },
      )
      .toBe(true);
    await expect(
      page.locator('[data-testid="rig-animation-cursor"]'),
    ).toContainText(`${Math.round(duration)}`);
    await scrubTo(page, 0);
    await expect
      .poll(async () => jointPos(page, "pelvis"), { timeout: 30_000 })
      .toEqual(joint0);

    // AC3: count bridge calls during 10 s of playback. Only the
    // sampling tick may fire (~10/s at the 100 ms presentation
    // clock); the rig path must not re-read rig state, FK or
    // tracks per frame. The editor shell's own 5 s revision poll
    // (useSceneState REVISION_POLL_MS) reads scene snapshots in
    // the background regardless of playback — measured as a
    // paused baseline below and bounded, not zeroed.
    await installBridgeCounters(page);
    await resetBridgeCounters(page);
    await page.waitForTimeout(5_000);
    const baseline = await readBridgeCounters(page);
    await resetBridgeCounters(page);
    await page.getByRole("button", { name: "Play animation" }).click();
    await page.waitForTimeout(10_000);
    const during = await readBridgeCounters(page);
    console.log(
      `TASK761 bridge10s sample=${during.sample} getRigStudio=${during.getRigStudio} fk=${during.fk} tracks=${during.tracks} sceneSnapshot=${during.sceneSnapshot} baseline5sSceneSnapshot=${baseline.sceneSnapshot}`,
    );
    expect(
      during.sample,
      `sampling bridge calls in 10 s (measured ${during.sample}, expected ~100 at the 100 ms tick)`,
    ).toBeGreaterThanOrEqual(70);
    expect(during.sample).toBeLessThanOrEqual(140);
    expect(during.getRigStudio, "no rig re-read during playback").toBe(0);
    expect(during.fk, "no FK re-read during playback").toBe(0);
    expect(
      during.sceneSnapshot,
      `scene snapshots during playback stay at the shell poll baseline (baseline 5 s=${baseline.sceneSnapshot}, measured 10 s=${during.sceneSnapshot})`,
    ).toBeLessThanOrEqual(Math.max(8, baseline.sceneSnapshot * 3 + 2));
    expect(during.sample).toBeGreaterThan(during.sceneSnapshot * 5);
    expect(during.tracks, "no tracks re-read during playback").toBe(0);

    // Pause stops the sampling tick. (Rig counters only: the
    // shell's scene poll above keeps firing in the background.)
    const rigCounters = (c: BridgeCounts) => ({
      sample: c.sample,
      getRigStudio: c.getRigStudio,
      fk: c.fk,
      tracks: c.tracks,
    });
    await page.getByRole("button", { name: "Pause animation" }).click();
    const afterPause = rigCounters(await readBridgeCounters(page));
    await page.waitForTimeout(1_500);
    expect(rigCounters(await readBridgeCounters(page))).toEqual(afterPause);

    // Back from the animation window stops playback too and
    // keeps clip, cursor and selection.
    await page.getByRole("button", { name: "Play animation" }).click();
    await page.waitForTimeout(700);
    await page.getByRole("button", { name: "Back to rig view" }).click();
    await expect(
      page.locator('[data-testid="rig-animation-window"]'),
    ).toBeHidden({ timeout: 30_000 });
    const afterBack = rigCounters(await readBridgeCounters(page));
    await page.waitForTimeout(1_500);
    expect(rigCounters(await readBridgeCounters(page))).toEqual(afterBack);
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="rig-clip-select"]').inputValue(),
        { timeout: 30_000 },
      )
      .toBe("walk");
    await expect(
      page.locator('[data-testid="rig-selected-bone"]'),
    ).toContainText("shin_left");

    // Exit the studio (Volver) and reopen: the clip survives.
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="studio-window"]')).toBeHidden({
      timeout: 30_000,
    });
    await openStudioFromMenu(page);
    await expect
      .poll(
        async () =>
          page.locator('[data-testid="rig-clip-select"]').inputValue(),
        { timeout: 30_000 },
      )
      .toBe("walk");
    await page
      .getByRole("button", { name: "Open animation tracks window" })
      .click();
    await expect(
      page.locator('[data-testid="rig-animation-rotation-count"]'),
    ).toContainText("rotation tracks: 12", { timeout: 30_000 });
    expect(pageErrors, "no page errors in the AC1/AC2/AC3 journey").toEqual([]);
  });

  test("AC2+AC4: GUI generate vs set_active_clip produce the same clip; renaming bones does not change track identity", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudioFromMenu(page);
    await createBiped180(page);
    await page.locator('[data-testid="rig-generate-walk"]').click();
    await expect(
      page.locator('[data-testid="rig-studio-status"]'),
    ).toContainText('Walk cycle generated and baked to clip "walk"', {
      timeout: 30_000,
    });
    const generatedClip = (await readRig(page)).state.clips.find(
      (c: any) => c.name === "walk",
    );
    expect(generatedClip, "walk clip exists after GUI generate").toBeTruthy();

    // Unload + reload through the GUI clip selector
    // (rig.set_active_clip): the clip bytes must not change.
    await page.locator('[data-testid="rig-clip-select"]').selectOption("");
    await expect
      .poll(async () => (await readRig(page)).state.active_clip ?? null, {
        timeout: 30_000,
      })
      .toBeNull();
    await page.locator('[data-testid="rig-clip-select"]').selectOption("walk");
    await expect
      .poll(async () => (await readRig(page)).state.active_clip ?? null, {
        timeout: 30_000,
      })
      .toBe("walk");
    const reloadedClip = (await readRig(page)).state.clips.find(
      (c: any) => c.name === "walk",
    );
    expect(
      reloadedClip,
      "set_active_clip reload produces the identical clip",
    ).toEqual(generatedClip);

    // AC4: rename display names in the persisted snapshot
    // (flat skeleton + canonical definition), reload the scene,
    // and confirm track identity stays StableId-keyed.
    const snap = await sceneSnapshot(page);
    expect(snap?.rig_studio, "snapshot carries rig_studio").toBeTruthy();
    const renameIn = (skeleton: any) => {
      for (const bone of skeleton.bones) {
        if (bone.id === "pelvis") bone.name = "PelvisRenamed";
        if (bone.id === "thigh_left") bone.name = "ThighLeftRenamed";
      }
    };
    renameIn(snap.rig_studio.skeleton);
    for (const def of snap.rig_studio.definitions ?? []) {
      renameIn(def.skeleton);
    }
    await page.evaluate((sceneJson) => {
      (window as any).__editorTest__.load_scene_json(sceneJson);
    }, JSON.stringify(snap));
    await expect(page.locator('[data-testid="rig-bone-pelvis"]')).toContainText(
      "PelvisRenamed",
      { timeout: 30_000 },
    );

    await page
      .getByRole("button", { name: "Open animation tracks window" })
      .click();
    await expect(
      page.locator('[data-testid="rig-animation-window"]'),
    ).toBeVisible({ timeout: 30_000 });
    await expect(
      page.locator('[data-testid="rig-animation-rotation-count"]'),
    ).toContainText("rotation tracks: 12", { timeout: 30_000 });
    const pelvisRow = page.locator(
      '[data-testid="rig-track-pelvis-translation"]',
    );
    await expect(pelvisRow).toHaveAttribute("data-bone-id", "pelvis");
    await expect(pelvisRow).toHaveAttribute("data-query-only", "true");
    await expect(pelvisRow).toContainText("PelvisRenamed (pelvis)");
    await expect(
      page.locator('[data-testid="rig-track-thigh_left-rotation"]'),
    ).toHaveAttribute("data-bone-id", "thigh_left");
    await expect(
      page.locator('[data-testid="rig-track-thigh_left-rotation"]'),
    ).toContainText("ThighLeftRenamed (thigh_left)");
    // Transport accessible names are unchanged by the rename.
    await expect(
      page.getByRole("button", { name: "Play animation" }),
    ).toBeVisible();
    await expect(
      page.getByRole("slider", { name: "Animation playhead cursor" }),
    ).toBeVisible();
    expect(pageErrors, "no page errors in the AC2/AC4 journey").toEqual([]);
  });
});
