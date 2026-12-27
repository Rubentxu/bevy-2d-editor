/**
 * Bundle asset audit (TASK-522 / DIST-03 AC #1, #4): verifies a
 * built `dist/` is autonomous — every runtime reference the app
 * makes resolves to a file inside the bundle, and nothing beyond
 * the announced inventory shipped.
 *
 *   node scripts/check-bundle-assets.mjs [distDir]
 *
 * Default distDir: `../dist` relative to this script. The announced
 * inventory is the same single source the loader and the Vite
 * build plugin use (`frontend/bundle-inventory.json`); gallery
 * sources are re-derived from the shipped manifests with the
 * gateway's rule. Also reports per-tree and total bundle sizes.
 * Exits 1 listing every missing/forbidden file.
 */
import { readdir, readFile, stat } from "node:fs/promises";
import { dirname, extname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import process from "node:process";

const scriptDir = dirname(fileURLToPath(import.meta.url));
const distDir = resolve(process.argv[2] ?? join(scriptDir, "..", "dist"));
const inventory = JSON.parse(
  await readFile(join(scriptDir, "..", "bundle-inventory.json"), "utf8"),
);

const failures = [];
const announced = new Set(["index.html", "LICENSE-MIT", "LICENSE-APACHE"]);

async function requireFile(rel, why) {
  const abs = join(distDir, rel);
  try {
    const info = await stat(abs);
    if (!info.isFile()) throw new Error("not a file");
    if (info.size === 0) failures.push(`empty announced file: ${rel} (${why})`);
  } catch {
    failures.push(`missing announced file: ${rel} (${why})`);
  }
}

// Samples: exactly the inventory files, under examples/<id>/.
let sampleCount = 0;
for (const [sampleId, definition] of Object.entries(inventory.samples)) {
  for (const file of definition.files) {
    const rel = `examples/${sampleId}/${file.localPath}`;
    announced.add(rel);
    sampleCount += 1;
    await requireFile(rel, `sample ${sampleId} file table`);
  }
}

// Gallery: index + manifests + the one source file per manifest.
const galleryIndexRel = "gallery/index.json";
announced.add(galleryIndexRel);
await requireFile(galleryIndexRel, "gallery index");
let manifestCount = 0;
try {
  const index = JSON.parse(await readFile(join(distDir, galleryIndexRel), "utf8"));
  const listed = Array.isArray(index.manifests) ? index.manifests : [];
  const galleryEntries = (await readdir(join(distDir, "gallery")))
    .filter((name) => name.endsWith(".gallery.json"))
    .sort();
  const expected = galleryEntries.map((name) => `/gallery/${name}`);
  if (JSON.stringify(listed) !== JSON.stringify(expected)) {
    failures.push(
      `gallery index mismatch: index lists ${JSON.stringify(listed)}, bundle contains ${JSON.stringify(expected)}`,
    );
  }
  for (const name of galleryEntries) {
    const rel = `gallery/${name}`;
    announced.add(rel);
    manifestCount += 1;
    const manifest = JSON.parse(await readFile(join(distDir, rel), "utf8"));
    const sourcePath = manifest.source?.path;
    if (!sourcePath) {
      failures.push(`gallery manifest ${name} declares no source.path`);
      continue;
    }
    const sourceRel =
      manifest.kind === "kit"
        ? `${sourcePath}/kit.json`
        : manifest.kind === "generator"
          ? `${sourcePath}/generator.json`
          : sourcePath;
    announced.add(sourceRel);
    await requireFile(sourceRel, `source of gallery manifest ${name}`);
  }
} catch (error) {
  failures.push(`cannot audit gallery: ${error instanceof Error ? error.message : String(error)}`);
}

for (const license of ["LICENSE-MIT", "LICENSE-APACHE"]) {
  await requireFile(license, "bundle license");
}

// PWA surface (TASK-529): the installable bundle must ship its
// manifest, generated service worker + build identity, and the
// declared icons — all versioned as one coherent shell.
for (const pwaFile of [
  "manifest.webmanifest",
  "sw.js",
  "build-identity.json",
  "pwa/icon-192.png",
  "pwa/icon-512.png",
]) {
  announced.add(pwaFile);
  await requireFile(pwaFile, "PWA shell (TASK-529)");
}

// Nothing beyond the announced inventory under the static trees:
// no source code, feedback notes, screenshots, or exports.
const STATIC_TREES = ["examples", "gallery", "kits"];
const ALLOWED_EXTENSIONS = new Set([".json", ".png"]);
async function walk(dirAbs, relBase) {
  const entries = await readdir(dirAbs, { withFileTypes: true });
  const files = [];
  for (const entry of entries) {
    const rel = relBase ? `${relBase}/${entry.name}` : entry.name;
    if (entry.isDirectory()) files.push(...(await walk(join(dirAbs, entry.name), rel)));
    else if (entry.isFile()) files.push(rel);
  }
  return files;
}
let staticFileCount = 0;
let staticBytes = 0;
for (const tree of STATIC_TREES) {
  const treeAbs = join(distDir, tree);
  let present = true;
  try {
    await stat(treeAbs);
  } catch {
    present = false;
  }
  if (!present) {
    if (tree !== "kits") failures.push(`missing static tree: ${tree}/`);
    continue;
  }
  for (const rel of await walk(treeAbs, tree)) {
    if (!announced.has(rel)) {
      failures.push(`unannounced file in bundle: ${rel}`);
    }
    if (!ALLOWED_EXTENSIONS.has(extname(rel).toLowerCase())) {
      failures.push(`forbidden extension in bundle static tree: ${rel}`);
    }
    staticFileCount += 1;
    staticBytes += (await stat(join(distDir, rel))).size;
  }
}

// Sizes: total bundle + static trees (the WASM/JS budgets live in
// check-bundle-size.mjs; this audit measures everything shipped).
let totalBytes = 0;
try {
  for (const rel of await walk(distDir, "")) {
    totalBytes += (await stat(join(distDir, rel))).size;
  }
} catch (error) {
  failures.push(`cannot measure bundle: ${error instanceof Error ? error.message : String(error)}`);
}

console.log(`bundle audit root: ${distDir}`);
console.log(`  samples: ${Object.keys(inventory.samples).length} announced, ${sampleCount} files required`);
console.log(`  gallery: ${manifestCount} manifests required (index + sources)`);
console.log(`  static trees (examples/ gallery/ kits/): ${staticFileCount} files, ${staticBytes} bytes`);
console.log(`  total bundle: ${totalBytes} bytes (${(totalBytes / 1024 / 1024).toFixed(2)} MiB)`);

if (failures.length > 0) {
  console.error(`bundle asset audit FAILED (${failures.length}):`);
  for (const failure of failures) console.error(`  - ${failure}`);
  process.exit(1);
}
console.log("bundle asset audit passed: every announced reference resolves inside the bundle, nothing unannounced shipped.");
