/**
 * TASK-765 — Pasar un fotograma de Sprite a Atlas conservando su procedencia.
 *
 * Drives the real editor over the Rust/WASM engine (own vite port via
 * playwright.task765.config.ts) and the native batch CLI:
 * - AC1: from an 8×8 sprite with two frames, send the second frame to
 *   Atlas through the real panel, return to the original frame and
 *   paint a later change; the Atlas source keeps its provenance
 *   (reference sprite_studio, frame 1, revision, pixels hash) and is
 *   identified as outdated against the live sprite revision.
 * - AC2: the Rust selection (GUI bridge) and the native batch
 *   (`editor-scene-cli sprite-to-atlas`) both select by reference and
 *   expected revision; the resulting provenance, dimensions, content
 *   hash and the decoded crop PNG bytes equal the chosen frame's
 *   flattened pixels; retrying does not duplicate the source.
 * - AC3: retrying does not duplicate sources (GUI + CLI); a stale
 *   revision, a removed origin (GUI document cleared or sidecar
 *   deleted) and an output outside the project (absolute or `..`) are
 *   rejected without overwriting the last valid atlas plan / crop /
 *   manifest; the web panel distinguishes the Rust plan from the
 *   host-delegated write.
 */
import { expect, test, type Page } from "@playwright/test";
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { PNG } from "pngjs";
import { waitForEditorReady } from "./helpers/waitForEditorReady";
import { openMenu } from "./helpers/canonical-ui";

const WASM_LOAD_TIMEOUT = 120_000;
const REPO = path.resolve(
  path.dirname(fileURLToPath(import.meta.url)),
  "..",
  "..",
);
const SOURCE_ID = "sprite_studio#frame-1";

const CUSTOM_SCENE = {
  version: "0.1",
  scene_id: "task765-sprite-atlas-scene",
  name: "Task765 Sprite to Atlas Scene",
  entities: [
    {
      id: "sprite-target",
      name: "Hero",
      components: [
        { type_id: "editor.Name", values: { name: "Hero" } },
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
    page.locator('[data-testid="hierarchy-entity-sprite-target"]'),
  ).toBeVisible({ timeout: 30_000 });
}

async function openStudio(
  page: Page,
  studio: "sprite" | "atlas",
): Promise<void> {
  if (await page.locator('[data-testid="studio-window"]').isVisible()) {
    await page.locator('[data-testid="studio-back"]').click();
    await expect(page.locator('[data-testid="editor-shell"]')).toBeVisible({
      timeout: 30_000,
    });
  }
  const toolsMenu = await openMenu(page, "tools");
  await toolsMenu.locator(`[data-testid="menu-item-${studio}-studio"]`).click();
  await expect(page.locator('[data-testid="studio-window"]')).toBeVisible({
    timeout: 30_000,
  });
  await expect(page.locator('[data-testid="studio-window"]')).toHaveAttribute(
    "data-studio",
    studio,
  );
  await expect(
    page.locator(`[data-testid="${studio}-studio-panel"]`),
  ).toBeVisible({ timeout: 30_000 });
  await expect(page.locator('[data-testid="editor-shell"]')).toBeHidden();
}

/** Read the persisted sprite document + Rust revision through the bridge. */
async function readSprite(
  page: Page,
): Promise<{ doc: any; revision: string | null }> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_sprite_studio();
    const parsed = typeof raw === "string" ? JSON.parse(raw) : raw;
    return {
      doc: parsed?.state?.document ?? null,
      revision: typeof parsed?.revision === "string" ? parsed.revision : null,
    };
  });
}

/** Read the persisted atlas state, occupancy and Rust source statuses. */
async function readAtlas(page: Page): Promise<any> {
  return page.evaluate(() => {
    const raw = (window as any).__editorTest__.get_atlas_studio();
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  });
}

async function flattenFrame(page: Page, frame: number): Promise<any> {
  return page.evaluate((f) => {
    const raw = (window as any).__editorTest__.sprite_studio_flatten(f);
    return typeof raw === "string" ? JSON.parse(raw) : raw;
  }, frame);
}

async function callBridge(
  page: Page,
  name: string,
  ...args: unknown[]
): Promise<any> {
  return page.evaluate(
    ({ fnName, fnArgs }) => {
      const raw = (window as any).__editorTest__[fnName](...fnArgs);
      return typeof raw === "string" ? JSON.parse(raw) : raw;
    },
    { fnName: name, fnArgs: args },
  );
}

async function setColor(page: Page, hex: string): Promise<void> {
  await page.locator('[data-testid="sprite-color"]').evaluate((el, value) => {
    const input = el as HTMLInputElement;
    const setter = Object.getOwnPropertyDescriptor(
      window.HTMLInputElement.prototype,
      "value",
    )?.set;
    setter?.call(input, value);
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
  }, hex);
}

function pixelAt(
  doc: any,
  frame: number,
  layer: number,
  x: number,
  y: number,
): number[] {
  return doc.frames[frame].layers[layer].pixels[y * doc.width + x];
}

async function clickCell(page: Page, x: number, y: number): Promise<void> {
  await page.locator(`[data-testid="sprite-cell-${x}-${y}"]`).click();
}

/**
 * Author an 8×8 @ 12 FPS sprite with two distinct frames and leave the
 * second frame (index 1) selected: frame 0 carries a red pixel at
 * (1,1); frame 1 carries blue at (2,2) and yellow at (5,4).
 */
async function createTwoFrameSprite(page: Page): Promise<void> {
  await page.locator('[data-testid="sprite-create-w"]').fill("8");
  await page.locator('[data-testid="sprite-create-h"]').fill("8");
  await page.locator('[data-testid="sprite-create-fps"]').fill("12");
  await page.locator('[data-testid="sprite-create"]').click();
  await expect
    .poll(async () => (await readSprite(page)).doc?.width ?? null, {
      timeout: 30_000,
    })
    .toBe(8);
  await expect
    .poll(async () => (await readSprite(page)).doc?.frames.length ?? 0)
    .toBe(1);

  await setColor(page, "#ff0000");
  await clickCell(page, 1, 1);
  await expect
    .poll(async () => pixelAt((await readSprite(page)).doc, 0, 0, 1, 1), {
      timeout: 30_000,
    })
    .toEqual([255, 0, 0, 255]);

  await page.locator('[data-testid="sprite-add-frame"]').click();
  await expect
    .poll(async () => (await readSprite(page)).doc?.frames.length ?? 0, {
      timeout: 30_000,
    })
    .toBe(2);
  await page.locator('[data-testid="sprite-frame-1"]').click();
  await expect(page.locator('[data-testid="sprite-frame-1"]')).toHaveAttribute(
    "aria-pressed",
    "true",
  );

  await setColor(page, "#3366ff");
  await clickCell(page, 2, 2);
  await expect
    .poll(async () => pixelAt((await readSprite(page)).doc, 1, 0, 2, 2), {
      timeout: 30_000,
    })
    .toEqual([51, 102, 255, 255]);
  await setColor(page, "#ffcc00");
  await clickCell(page, 5, 4);
  await expect
    .poll(async () => pixelAt((await readSprite(page)).doc, 1, 0, 5, 4), {
      timeout: 30_000,
    })
    .toEqual([255, 204, 0, 255]);
}

async function downloadSpriteJson(page: Page): Promise<any> {
  const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
  await page.locator('[data-testid="sprite-export"]').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("sprite.sprite.json");
  const file = await download.path();
  if (!file) throw new Error("download produced no path");
  return JSON.parse(fs.readFileSync(file, "utf8"));
}

/** Flattened RGBA pixels (chosen frame) as a raw RGBA byte buffer. */
function pixelsToRgbaBuffer(flat: any): Buffer {
  const buf = Buffer.alloc(flat.width * flat.height * 4);
  for (let i = 0; i < flat.pixels.length; i++) {
    buf.set(flat.pixels[i], i * 4);
  }
  return buf;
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

function runCli(argv: string[]) {
  const r = spawnSync(resolveSceneCli(), argv, {
    encoding: "utf8",
    timeout: 60_000,
  });
  return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "" };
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
  const result = runCli(argv);
  expect(result.status, `cli ${argv[0]} failed: ${result.stderr}`).toBe(0);
  const env = parseEnvelope(result.stdout);
  expect(env, "CLI prints a JSON envelope").not.toBeNull();
  expect(env.ok).toBe(true);
  return env;
}

function cliError(argv: string[]) {
  const result = runCli(argv);
  let env: any = null;
  try {
    env = JSON.parse(result.stderr.trim());
  } catch {
    env = parseEnvelope(result.stderr);
  }
  return { ...result, env };
}

test.describe("TASK-765 Pasar un fotograma de Sprite a Atlas conservando su procedencia", () => {
  test("AC1: enviar el segundo fotograma al Atlas y volver al original identifica la fuente desactualizada", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudio(page, "sprite");
    await createTwoFrameSprite(page);

    const before = await readSprite(page);
    expect(before.doc.frames.length).toBe(2);
    expect(before.revision).toBeTruthy();

    // Send the selected second frame (index 1) to Atlas.
    await page.locator('[data-testid="sprite-send-to-atlas"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "Frame 2 → Atlas (added)",
    );
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "plan calculado en Rust; escritura delegada al host",
    );

    const atlas = await readAtlas(page);
    expect(atlas.ok).toBe(true);
    expect(atlas.state.sources.length).toBe(1);
    const source = atlas.state.sources[0];
    expect(source.id).toBe(SOURCE_ID);
    expect(source.provenance).toEqual({
      reference: "sprite_studio",
      frame: 1,
      revision: before.revision,
    });
    expect(source.source_size).toEqual({ w: 8, h: 8 });
    expect(source.content_hash).toMatch(/^[0-9a-f]{64}$/);

    // The stored pixel hash is the SHA-256 of the flattened chosen frame.
    const flat1 = await flattenFrame(page, 1);
    const expectedBytes = pixelsToRgbaBuffer(flat1);
    expect(source.content_hash).toBe(
      createHash("sha256").update(expectedBytes).digest("hex"),
    );
    const currentEntry = atlas.source_statuses.find(
      (entry: any) => entry.id === SOURCE_ID,
    );
    expect(currentEntry?.status).toBe("current");

    // Return to the original frame (index 0) and make a later change.
    await page.locator('[data-testid="sprite-frame-0"]').click();
    await expect(
      page.locator('[data-testid="sprite-frame-0"]'),
    ).toHaveAttribute("aria-pressed", "true");
    const flat0 = await flattenFrame(page, 0);
    expect(flat0.pixels[1 * 8 + 1]).toEqual([255, 0, 0, 255]);
    expect(flat0.pixels[2 * 8 + 2]).toEqual([0, 0, 0, 0]);

    await setColor(page, "#00ff00");
    await clickCell(page, 3, 3);
    await expect
      .poll(async () => pixelAt((await readSprite(page)).doc, 0, 0, 3, 3), {
        timeout: 30_000,
      })
      .toEqual([0, 255, 0, 255]);
    const after = await readSprite(page);
    expect(after.revision).not.toBe(before.revision);
    expect(after.doc.frames.length).toBe(2);

    // Atlas now identifies the stored source as outdated.
    await openStudio(page, "atlas");
    const sourceButton = page.locator(
      `[data-testid="atlas-source-${SOURCE_ID}"]`,
    );
    await expect(sourceButton).toBeVisible({ timeout: 30_000 });
    await expect(sourceButton).toHaveAttribute(
      "data-origin-status",
      "outdated",
    );
    await expect(sourceButton).toHaveAttribute("data-stale", "true");
    const provenance = page.locator(
      `[data-testid="atlas-source-provenance-${SOURCE_ID}"]`,
    );
    await expect(provenance).toContainText("origen sprite_studio#1");
    await expect(provenance).toContainText(
      `rev ${before.revision!.slice(0, 12)}…`,
    );
    const statusLine = page.locator(
      `[data-testid="atlas-source-status-${SOURCE_ID}"]`,
    );
    await expect(statusLine).toHaveAttribute("data-status", "outdated");
    await expect(statusLine).toContainText(
      "Fuente desactualizada — el origen cambió de revisión",
    );

    const atlasAfter = await readAtlas(page);
    expect(atlasAfter.state.sources.length).toBe(1);
    expect(atlasAfter.state.sources[0].provenance.revision).toBe(
      before.revision,
    );
    const outdatedEntry = atlasAfter.source_statuses.find(
      (entry: any) => entry.id === SOURCE_ID,
    );
    expect(outdatedEntry?.status).toBe("outdated");
    expect(outdatedEntry?.current_revision).toBe(after.revision);
    expect(pageErrors).toEqual([]);
  });

  test("AC2: selección por referencia y revisión en Rust y lote nativo; dimensiones y bytes del recorte coinciden con el cuadro", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudio(page, "sprite");
    await createTwoFrameSprite(page);

    const sprite = await readSprite(page);
    await page.locator('[data-testid="sprite-send-to-atlas"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "Frame 2 → Atlas (added)",
    );
    const atlas = await readAtlas(page);
    const guiSource = atlas.state.sources[0];
    expect(guiSource.id).toBe(SOURCE_ID);
    expect(guiSource.provenance.revision).toBe(sprite.revision);

    // Export the GUI-authored sidecar and seed a temp project for the CLI.
    const exported = await downloadSpriteJson(page);
    expect(exported).toEqual(sprite.doc);
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "task765-ac2-"));
    const project = path.join(root, "project");
    fs.mkdirSync(path.join(project, "sprites"), { recursive: true });
    const sidecar = path.join(project, "sprites", "hero.sprite.json");
    fs.writeFileSync(sidecar, JSON.stringify(exported, null, 2) + "\n");
    const cliArgs = [
      "sprite-to-atlas",
      "--project-dir",
      project,
      "--sprite",
      "sprites/hero.sprite.json",
      "--frame",
      "1",
      "--expected-revision",
      sprite.revision!,
      "--output-dir",
      "atlas-sources",
    ];

    const env = cliOk(cliArgs);
    expect(env.command).toBe("sprite-to-atlas");
    expect(env.frame).toBe(1);
    expect(env.reference).toBe("sprites/hero.sprite.json");
    expect(env.source_id).toBe("sprites/hero.sprite.json#frame-1");
    expect(env.revision).toBe(sprite.revision);
    expect(env.width).toBe(guiSource.source_size.w);
    expect(env.height).toBe(guiSource.source_size.h);
    expect(env.width).toBe(8);
    expect(env.height).toBe(8);
    expect(env.status).toBe("added");
    expect(env.sources).toBe(1);
    expect(env.content_hash).toBe(guiSource.content_hash);
    expect(env.crop_path).toBe(
      path.join(project, "atlas-sources", path.basename(env.crop_path)),
    );
    expect(env.manifest_path).toBe(
      path.join(project, "atlas-sources", "sources.json"),
    );

    // Compare decoded crop dimensions and RGBA bytes with the chosen frame.
    const flat1 = await flattenFrame(page, 1);
    expect(flat1.ok).toBe(true);
    expect([flat1.width, flat1.height]).toEqual([8, 8]);
    const expectedBytes = pixelsToRgbaBuffer(flat1);
    expect(createHash("sha256").update(expectedBytes).digest("hex")).toBe(
      env.content_hash,
    );
    const decoded = PNG.sync.read(fs.readFileSync(env.crop_path));
    expect(decoded.width).toBe(flat1.width);
    expect(decoded.height).toBe(flat1.height);
    expect(Buffer.from(decoded.data).equals(expectedBytes)).toBe(true);

    const manifest = JSON.parse(fs.readFileSync(env.manifest_path, "utf8"));
    expect(manifest.format_version).toBe(1);
    expect(manifest.sources.length).toBe(1);
    expect(manifest.sources[0]).toMatchObject({
      id: "sprites/hero.sprite.json#frame-1",
      reference: "sprites/hero.sprite.json",
      frame: 1,
      revision: sprite.revision,
      width: 8,
      height: 8,
      content_hash: env.content_hash,
      file: path.basename(env.crop_path),
    });

    // Repeating the same reference + revision does not duplicate sources.
    const retry = cliOk(cliArgs);
    expect(retry.status).toBe("unchanged");
    expect(retry.sources).toBe(1);
    const manifestRetry = JSON.parse(
      fs.readFileSync(env.manifest_path, "utf8"),
    );
    expect(manifestRetry.sources.length).toBe(1);
    const cropAfterRetry = PNG.sync.read(fs.readFileSync(env.crop_path));
    expect(Buffer.from(cropAfterRetry.data).equals(expectedBytes)).toBe(true);

    // A later sprite change rejects the stale expected revision without
    // overwriting the last valid crop and manifest.
    const validCrop = fs.readFileSync(env.crop_path);
    const validManifest = fs.readFileSync(env.manifest_path);
    const changed = JSON.parse(JSON.stringify(exported));
    changed.frames[1].layers[0].pixels[0] = [9, 8, 7, 255];
    fs.writeFileSync(sidecar, JSON.stringify(changed, null, 2) + "\n");
    const stale = cliError(cliArgs);
    expect(stale.status).toBe(4);
    expect(stale.env?.error?.code).toBe("revision_conflict");
    expect(fs.readFileSync(env.crop_path).equals(validCrop)).toBe(true);
    expect(fs.readFileSync(env.manifest_path).equals(validManifest)).toBe(true);
    expect(pageErrors).toEqual([]);
    fs.rmSync(root, { recursive: true, force: true });
  });

  test("AC3: reintento sin duplicar, rechazo de origen retirado o salida fuera del proyecto y plan vs escritura delegada", async ({
    page,
  }) => {
    test.setTimeout(300_000);
    const pageErrors: string[] = [];
    page.on("pageerror", (e) => pageErrors.push(String(e)));

    await bootEditor(page);
    await loadCustomScene(page);
    await openStudio(page, "sprite");
    await createTwoFrameSprite(page);

    const sprite = await readSprite(page);
    // First send adds one source; retrying the same selection is unchanged.
    await page.locator('[data-testid="sprite-send-to-atlas"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "Frame 2 → Atlas (added)",
    );
    const firstAtlas = await readAtlas(page);
    expect(firstAtlas.state.sources.length).toBe(1);
    expect(firstAtlas.state.sources[0].provenance.revision).toBe(
      sprite.revision,
    );
    await page.locator('[data-testid="sprite-send-to-atlas"]').click();
    await expect(page.locator('[data-testid="sprite-status"]')).toContainText(
      "Frame 2 → Atlas (unchanged)",
    );
    const retryAtlas = await readAtlas(page);
    expect(retryAtlas.state.sources.length).toBe(1);

    // Plan computed in Rust and kept as the last valid result.
    const packed = await callBridge(page, "atlas_studio_repack");
    expect(packed.ok).toBe(true);
    expect(packed.state.plan).toBeTruthy();
    const fingerprint = packed.state.plan.fingerprint;
    const occupancy = packed.occupancy;
    expect(occupancy).toBeGreaterThan(0);

    // Stale expected revision (CAS) rejected, atlas state and plan intact.
    const stale = await callBridge(
      page,
      "atlas_studio_add_sprite_frame",
      1,
      "0".repeat(64),
    );
    expect(stale.ok).toBe(false);
    expect(String(stale.error)).toContain("revision conflict");
    let after = await readAtlas(page);
    expect(after.state.sources.length).toBe(1);
    expect(after.state.plan.fingerprint).toBe(fingerprint);
    expect(after.occupancy).toBe(occupancy);

    // Export the sidecar and seed a valid native result before rejections.
    const exported = await downloadSpriteJson(page);
    const root = fs.mkdtempSync(path.join(os.tmpdir(), "task765-ac3-"));
    const project = path.join(root, "project");
    fs.mkdirSync(path.join(project, "sprites"), { recursive: true });
    const sidecar = path.join(project, "sprites", "hero.sprite.json");
    fs.writeFileSync(sidecar, JSON.stringify(exported, null, 2) + "\n");
    const cliArgs = (outputDir: string) => [
      "sprite-to-atlas",
      "--project-dir",
      project,
      "--sprite",
      "sprites/hero.sprite.json",
      "--frame",
      "1",
      "--expected-revision",
      sprite.revision!,
      "--output-dir",
      outputDir,
    ];
    const seeded = cliOk(cliArgs("atlas-sources"));
    expect(seeded.status).toBe("added");
    expect(seeded.sources).toBe(1);
    const validCrop = fs.readFileSync(seeded.crop_path);
    const validManifest = fs.readFileSync(seeded.manifest_path);

    // Output outside the project (absolute and via ..) rejected before
    // writing anything; last valid crop and manifest stay byte-identical.
    const outside = path.join(root, "outside");
    const outsideRun = cliError(cliArgs(outside));
    expect(outsideRun.status).toBe(5);
    expect(outsideRun.env?.error?.code).toBe("invalid_input");
    expect(String(outsideRun.env?.error?.message)).toContain(
      "outside project root",
    );
    expect(fs.existsSync(path.join(outside, "sources.json"))).toBe(false);
    expect(fs.readFileSync(seeded.crop_path).equals(validCrop)).toBe(true);
    expect(fs.readFileSync(seeded.manifest_path).equals(validManifest)).toBe(
      true,
    );
    const relEscape = cliError(cliArgs("../escape-765"));
    expect(relEscape.status).toBe(5);
    expect(relEscape.env?.error?.code).toBe("invalid_input");
    expect(fs.existsSync(path.join(root, "escape-765", "sources.json"))).toBe(
      false,
    );
    expect(fs.readFileSync(seeded.manifest_path).equals(validManifest)).toBe(
      true,
    );

    // Removed origin in the web app: clearing the sprite document rejects
    // the send and leaves the stored source and plan untouched.
    const cleared = await callBridge(page, "sprite_studio_clear");
    expect(cleared.ok).toBe(true);
    expect(cleared.state).toBeNull();
    const removed = await callBridge(
      page,
      "atlas_studio_add_sprite_frame",
      1,
      sprite.revision!,
    );
    expect(removed.ok).toBe(false);
    expect(String(removed.error)).toContain("origin removed");
    after = await readAtlas(page);
    expect(after.state.sources.length).toBe(1);
    expect(after.state.sources[0].provenance.revision).toBe(sprite.revision);
    expect(after.state.plan.fingerprint).toBe(fingerprint);
    expect(after.occupancy).toBe(occupancy);
    const removedEntry = after.source_statuses.find(
      (entry: any) => entry.id === SOURCE_ID,
    );
    expect(removedEntry?.status).toBe("origin_removed");

    // Removed origin in the native batch: deleting the sidecar rejects
    // without overwriting the last valid crop and manifest.
    fs.rmSync(sidecar);
    const missing = cliError(cliArgs("atlas-sources"));
    expect(missing.status).toBe(3);
    expect(missing.env?.error?.code).toBe("not_found");
    expect(fs.readFileSync(seeded.crop_path).equals(validCrop)).toBe(true);
    expect(fs.readFileSync(seeded.manifest_path).equals(validManifest)).toBe(
      true,
    );

    // Web panel distinguishes the Rust plan from the host-delegated write.
    await openStudio(page, "atlas");
    const sourceButton = page.locator(
      `[data-testid="atlas-source-${SOURCE_ID}"]`,
    );
    await expect(sourceButton).toBeVisible({ timeout: 30_000 });
    await expect(sourceButton).toHaveAttribute(
      "data-origin-status",
      "origin_removed",
    );
    await expect(sourceButton).toHaveAttribute("data-stale", "false");
    await expect(
      page.locator(`[data-testid="atlas-source-status-${SOURCE_ID}"]`),
    ).toContainText("Origen retirado — no se puede refrescar");
    await expect(
      page.locator('[data-testid="atlas-plan-state"]'),
    ).toContainText("Plan vigente");
    await expect(
      page.locator('[data-testid="atlas-plan-summary"]'),
    ).toContainText(`Fingerprint: ${fingerprint.slice(0, 12)}…`);
    const delegated = page.locator('[data-testid="atlas-delegated-write"]');
    await expect(delegated).toContainText(
      "Plan Rust (cálculo) · escritura delegada al host.",
    );
    await expect(delegated).toContainText("no escribe archivos en disco");
    await expect(delegated).toContainText("sprite-to-atlas");
    await expect(delegated).toContainText("atlas-pack");
    expect(pageErrors).toEqual([]);
    fs.rmSync(root, { recursive: true, force: true });
  });
});
