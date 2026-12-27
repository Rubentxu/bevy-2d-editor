#!/usr/bin/env node
/**
 * TASK-556 — SDK import check for the LUMI atlas (AC2, SDK route).
 *
 * Imports `lumi.png` (seed 4201) into a temp project through the
 * public SDK (`EditorSdk.importAssetFile` → CLI `asset-import`),
 * verifies stored bytes + sidecar, then re-imports the seed-4202
 * regeneration under the same name (AC3 replacement on the SDK
 * route) and verifies the stored bytes changed to the variant.
 *
 * Run from the repo root (dist SDK + debug CLI must exist):
 *   node examples/lumi/arte/check-sdk-import.mjs
 * Overrides: EDITOR_SCENE_CLI=<path to editor-scene-cli>
 */
import { execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const { EditorSdk } = await import(
  join(repoRoot, "frontend/src/sdk/dist/client.js")
);
const { createNodeCliTransport } = await import(
  join(repoRoot, "frontend/src/sdk/dist/cli-transport.js")
);

function log(name, data) {
  console.log(`TASK556SDK[${name}] ` + JSON.stringify(data));
}
function sha256(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}
function fail(message) {
  log("FAIL", { message });
  process.exit(1);
}

function locateCli() {
  if (process.env.EDITOR_SCENE_CLI) return resolve(process.env.EDITOR_SCENE_CLI);
  for (const profile of ["debug", "release"]) {
    const candidate = join(repoRoot, "target", profile, "editor-scene-cli");
    if (existsSync(candidate)) return candidate;
  }
  fail("editor-scene-cli not found; build it or set EDITOR_SCENE_CLI");
}

const cliPath = locateCli();
const projectDir = mkdtempSync(join(tmpdir(), "t556-sdk-project-"));
const variantDir = mkdtempSync(join(tmpdir(), "t556-sdk-variant-"));
let transport;
try {
  // Regenerate seed 4202 with the committed external generator.
  execFileSync("python3", [join(here, "generar.py"), "--seed", "4202", "--out", variantDir], {
    stdio: "pipe",
  });
  const src4201 = join(here, "lumi.png");
  const src4202 = join(variantDir, "lumi.png");
  const hash4201 = sha256(readFileSync(src4201));
  const hash4202 = sha256(readFileSync(src4202));
  if (hash4201 === hash4202) fail("4202 regeneration unexpectedly identical");
  log("cli", { cliPath, projectDir, hash4201, hash4202 });

  transport = createNodeCliTransport({ cliPath });
  const sdk = new EditorSdk({ projectDir, transport });

  const imported = await sdk.importAssetFile({
    fromPath: src4201,
    name: "lumi.png",
    mimeType: "image/png",
  });
  log("import4201", imported);
  if (!imported.ok || imported.id !== "lumi.png" || imported.kind !== "Texture") {
    fail("import4201 envelope mismatch");
  }
  const stored1 = readFileSync(join(projectDir, "resources", "lumi.png"));
  const sidecar = JSON.parse(
    readFileSync(join(projectDir, "resources", "lumi.png.meta.json"), "utf8"),
  );
  log("stored4201", {
    stored_sha256: sha256(stored1),
    sidecar_mime: sidecar.mime_type,
    sidecar_size: sidecar.size_bytes,
  });
  if (sha256(stored1) !== hash4201) fail("stored bytes differ from 4201 source");
  if (sidecar.mime_type !== "image/png" || sidecar.size_bytes !== stored1.length) {
    fail("sidecar mismatch after 4201 import");
  }

  // Replacement under the same name: reference (`lumi.png`) conserved.
  const replaced = await sdk.importAssetFile({
    fromPath: src4202,
    name: "lumi.png",
    mimeType: "image/png",
  });
  const stored2 = readFileSync(join(projectDir, "resources", "lumi.png"));
  log("replaced4202", {
    id: replaced.id,
    stored_sha256: sha256(stored2),
  });
  if (replaced.id !== "lumi.png") fail("replacement changed the asset id");
  if (sha256(stored2) !== hash4202) fail("stored bytes differ from 4202 variant");

  log("PASS", { hash4201, hash4202 });
} finally {
  transport?.close?.();
  rmSync(projectDir, { recursive: true, force: true });
  rmSync(variantDir, { recursive: true, force: true });
}
