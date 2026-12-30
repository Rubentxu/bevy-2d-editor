/**
 * TASK-792 — edit one Lumi-gravedad level resource through the GUI.
 *
 * AC1 (GUI half): import a clean copy of the gravity campaign
 * project (examples/lumi/campana/gravedad/project) through the
 * File menu into the real OPFS store, select `pickup_1` in the
 * hierarchy, set its `editor.Transform2D.translation.x` from the
 * authored -180 to -172 in the Inspector, save with Ctrl+S,
 * export the project backup, and read the edited scene back from
 * the exported zip bytes. The exported copy lands in
 * $TASK792_GUI_OUT/guicopy (default: os.tmpdir()/task792-gui) for
 * scripts/validar-campana-792.mjs to compare against the agent
 * (editor-scene-cli) copy and to build the Linux package.
 *
 * Visible GUI controls only for writes; page.evaluate reads the
 * scene snapshot for asserts (TASK-557/809 rules). The pristine
 * source project is never mutated: the import works on a temp
 * copy whose bytes are hash-compared against the source first.
 *
 * Run: cd frontend && npx playwright test tests/task792-gravedad-edit.spec.ts
 *        --config=playwright.task792.config.ts --reporter=line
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
const SPEC_DIR = path.dirname(fileURLToPath(import.meta.url));
const REPO = path.resolve(SPEC_DIR, "../..");
const PROJECT = path.join(REPO, "examples/lumi/campana/gravedad/project");
const NAMED_ENTITIES = 10;
const EDIT = {
  scene: "nivel-1",
  entity: "pickup_1",
  component: "editor.Transform2D",
  field: "translation.x",
  from: -180,
  to: -172,
};
const OUT_DIR =
  process.env.TASK792_GUI_OUT ?? path.join(REPO, "target/task792-gui");

function log792(name: string, data: Record<string, unknown>): void {
  // eslint-disable-next-line no-console
  console.log(`TASK792[${name}] ` + JSON.stringify(data));
}

const sha256 = (b: Buffer | string): string =>
  createHash("sha256").update(b).digest("hex");

// Deterministic STORE zip (same container as TASK-523/809).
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
  for (const b of data) {
    c = CRC_TABLE[(c ^ b) & 0xff] ^ (c >>> 8);
  }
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
    local.writeUInt16LE(0, 10);
    local.writeUInt16LE(0x21, 12);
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
    cen.writeUInt16LE(0x21, 12);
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
  end.writeUInt16LE(20, 4);
  end.writeUInt16LE(20, 6);
  end.writeUInt16LE(sorted.length, 8);
  end.writeUInt16LE(sorted.length, 10);
  end.writeUInt32LE(cenSize, 12);
  end.writeUInt32LE(offset, 16);
  return Buffer.concat([...body, ...central, end]);
}

function copyDir(src: string, dst: string): void {
  fs.mkdirSync(dst, { recursive: true });
  for (const entry of fs.readdirSync(src, { withFileTypes: true })) {
    const s = path.join(src, entry.name);
    const d = path.join(dst, entry.name);
    if (entry.isDirectory()) copyDir(s, d);
    else fs.copyFileSync(s, d);
  }
}

function walkFiles(root: string, base = root): string[] {
  const out: string[] = [];
  for (const entry of fs.readdirSync(root, { withFileTypes: true })) {
    const p = path.join(root, entry.name);
    if (entry.isDirectory()) out.push(...walkFiles(p, base));
    else out.push(path.relative(base, p).split(path.sep).join("/"));
  }
  return out.sort();
}

/** Clean copy of the gravity project (the source is never mutated). */
function cleanProjectCopy(tag: string): { root: string; zip: string } {
  const work = fs.mkdtempSync(path.join(os.tmpdir(), `task792-${tag}-`));
  const root = path.join(work, "project");
  copyDir(PROJECT, root);
  expect(walkFiles(root)).toEqual(walkFiles(PROJECT));
  const files: Array<{ path: string; data: Buffer }> = [];
  for (const rel of walkFiles(root)) {
    const data = fs.readFileSync(path.join(root, rel));
    expect(sha256(data), `clean copy byte-identical: ${rel}`).toBe(
      sha256(fs.readFileSync(path.join(PROJECT, rel))),
    );
    files.push({ path: rel, data });
  }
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
  const zip = path.join(work, "gravedad-792.zip");
  fs.writeFileSync(zip, buildStoreZip(files));
  log792("clean-copy", { root, zip, files: files.length });
  return { root, zip };
}

async function snapshot(page: Page): Promise<any> {
  return snapshotCanonical(page as any);
}

function transformX(snap: any, id: string): number | null {
  const entity = (snap?.entities ?? []).find((e: any) => e.id === id);
  const comp = (entity?.components ?? []).find(
    (c: any) => c.type_id === EDIT.component,
  );
  const x = comp?.values?.translation?.x;
  return typeof x === "number" ? x : null;
}

async function importBackupViaGui(page: Page, zipPath: string): Promise<void> {
  const dropdown = await openMenu(page, "file");
  const chooserPromise = page.waitForEvent("filechooser", { timeout: 15_000 });
  await dropdown.locator('[data-testid="import-project-backup-btn"]').click();
  const chooser = await chooserPromise;
  await chooser.setFiles(zipPath);
  const confirm = page.locator('[data-testid="confirm-dialog-confirm-btn"]');
  for (let i = 0; i < 16; i++) {
    if (await confirm.isVisible().catch(() => false)) {
      await confirm.click();
      break;
    }
    if (((await snapshot(page))?.entities ?? []).length === NAMED_ENTITIES)
      break;
    await page.waitForTimeout(500);
  }
  await expect
    .poll(async () => ((await snapshot(page))?.entities ?? []).length, {
      timeout: 60_000,
      message: "imported gravedad nivel-1 shows 10 entities",
    })
    .toBe(NAMED_ENTITIES);
}

async function selectEntity(page: Page, id: string): Promise<void> {
  await page.locator(`[data-testid="hierarchy-entity-${id}"]`).click();
  await expect(page.locator('[data-testid="field-translation-x"]')).toBeVisible(
    { timeout: 15_000 },
  );
}

async function typeFieldEnter(
  page: Page,
  testid: string,
  value: string,
): Promise<void> {
  const input = page.locator(`[data-testid="${testid}"]`).first();
  await input.click();
  await page.keyboard.press("Control+a");
  await page.keyboard.type(value);
  await page.keyboard.press("Enter");
}

test("gravedad nivel-1 pickup_1 translation.x edited via GUI Inspector and exported", async ({
  page,
}) => {
  test.setTimeout(600_000);
  await page.setViewportSize({ width: 1920, height: 1080 });
  const copy = cleanProjectCopy("edit");
  fs.mkdirSync(OUT_DIR, { recursive: true });
  const guiCopy = path.join(OUT_DIR, "guicopy");
  fs.rmSync(guiCopy, { recursive: true, force: true });

  await page.goto("/?skip-welcome=1");
  await expect(page.locator('[data-testid="topbar"]')).toBeVisible({
    timeout: WASM_LOAD_TIMEOUT,
  });
  await waitForEditorReady(page, WASM_LOAD_TIMEOUT);
  await dismissOnboardingIfVisible(page);
  await importBackupViaGui(page, copy.zip);
  await page.waitForTimeout(1000);

  // Authored value before the edit.
  const before = transformX(await snapshot(page), EDIT.entity);
  expect(before, "pickup_1 authored translation.x").toBe(EDIT.from);

  // The GUI edit itself: hierarchy selection + Inspector field.
  await selectEntity(page, EDIT.entity);
  await typeFieldEnter(
    page,
    "field-translation-x",
    String(EDIT.to),
  );
  await expect
    .poll(async () => transformX(await snapshot(page), EDIT.entity), {
      timeout: 15_000,
      message: "translation.x committed via Inspector",
    })
    .toBe(EDIT.to);

  // Save in place (Ctrl+S), dirty dot clears.
  await page.keyboard.press("Control+s");
  await expect(page.locator('[data-testid="toast-success"]')).toContainText(
    "Saved scene",
    { timeout: 20_000 },
  );
  await expect(
    page.locator(
      '[data-testid="scene-tabs"] .scene-tab.active .scene-tab-dirty-dot',
    ),
  ).toHaveCount(0, { timeout: 10_000 });

  // Export the project backup and read the persisted bytes back.
  const dropdown = await openMenu(page, "file");
  const downloadPromise = page.waitForEvent("download", { timeout: 30_000 });
  await dropdown.locator('[data-testid="export-project-backup-btn"]').click();
  const download = await downloadPromise;
  expect(download.suggestedFilename()).toBe("bevy2d-project-backup.zip");
  const downloadedPath = await download.path();
  expect(downloadedPath).toBeTruthy();
  const zipPath = path.join(OUT_DIR, "gravedad-gui-backup.zip");
  fs.copyFileSync(downloadedPath!, zipPath);

  const unzip = spawnSync(
    "python3",
    [
      "-c",
      "import sys,zipfile; zipfile.ZipFile(sys.argv[1]).extractall(sys.argv[2])",
      zipPath,
      guiCopy,
    ],
    { encoding: "utf8" },
  );
  expect(unzip.status, `unzip export: ${unzip.stderr}`).toBe(0);

  // Diagnostic: where did the GUI save land inside the export?
  const exportedFiles = walkFiles(guiCopy);
  const pickupSightings: Array<{ file: string; x: number | null }> = [];
  for (const rel of exportedFiles) {
    if (!rel.endsWith(".json")) continue;
    try {
      const doc = JSON.parse(
        fs.readFileSync(path.join(guiCopy, rel), "utf8"),
      );
      for (const e of doc.entities ?? []) {
        if (e.id !== EDIT.entity) continue;
        const comp = (e.components ?? []).find(
          (c: any) => c.type_id === EDIT.component,
        );
        pickupSightings.push({
          file: rel,
          x: comp?.values?.translation?.x ?? null,
        });
      }
    } catch {
      /* non-scene json */
    }
  }
  log792("exported-files", { files: exportedFiles, pickupSightings });

  // The editor's Ctrl+S save persists the imported scene under a
  // NEW file named by its display name
  // (`scenes/El despertar (gravedad).scene.json`, x=-172 above);
  // the imported `scenes/nivel-1.scene.json` stays pristine in
  // the store. The GUI-edited bytes are that named file — record
  // its real path instead of pretending the save overwrote
  // nivel-1. The harness compares this document semantically
  // against the agent-edited nivel-1.
  const sighting = pickupSightings.find(
    (s) => s.file.startsWith("scenes/") && s.x === EDIT.to,
  );
  expect(sighting, "exported scene file carrying the GUI edit").toBeTruthy();
  const editedScenePath = path.join(guiCopy, sighting!.file);
  const editedBytes = fs.readFileSync(editedScenePath);
  const editedDoc = JSON.parse(editedBytes.toString("utf8"));
  const exportedEntity = (editedDoc.entities ?? []).find(
    (e: any) => e.id === EDIT.entity,
  );
  const exportedComp = (exportedEntity?.components ?? []).find(
    (c: any) => c.type_id === EDIT.component,
  );
  const exportedX = exportedComp?.values?.translation?.x;
  expect(exportedX, "persisted pickup_1 translation.x in exported zip").toBe(
    EDIT.to,
  );

  const evidence = {
    task: "TASK-792",
    route: "gui",
    edit: EDIT,
    snapshot_x_before: before,
    snapshot_x_after: transformX(await snapshot(page), EDIT.entity),
    exported_scene_file: sighting!.file,
    exported_scene_sha256: sha256(editedBytes),
    exported_scene_doc_id: editedDoc.id ?? null,
    exported_scene_doc_name: editedDoc.name ?? null,
    exported_zip_sha256: sha256(fs.readFileSync(zipPath)),
    exported_scene_x: exportedX,
    guicopy: guiCopy,
    zip: zipPath,
  };
  fs.writeFileSync(
    path.join(OUT_DIR, "task792-gui-evidence.json"),
    JSON.stringify(evidence, null, 2) + "\n",
  );
  log792("evidence", evidence);
});
