#!/usr/bin/env node
/**
 * TASK-558 [LUMI-04] — CLI verification of the built level.
 *
 * TASK-629: the TS producer (build.mjs) is retired; the level is
 * now produced from Rust (`examples/rust-consumer` lumi-despertar).
 * This verifier never used the TS SDK (pure CLI spawn) and stays.
 * Reads the
 * exact stored scene through the public `editor-scene-cli` binary
 * (get/open/entity-list/list), checks IDs/roles/positions/
 * references/rules data against the spec below, reopens twice to
 * prove ID persistence, and plays the exact scene file through the
 * `play-scene` product binary (win 3/3, lose by guardian, door at
 * 1/3 does not win, RESTART then win).
 *
 * Usage (from the repo root, binaries built with bld rust):
 *   node examples/lumi/sdk/verify-cli.mjs [--project-dir DIR]
 *        [--cli PATH] [--play-scene PATH]
 * Overrides: EDITOR_SCENE_CLI, PLAY_SCENE.
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const projectDir = resolve(opt("--project-dir", join(here, "project")));
const scenePath = "scenes/el-despertar.scene.json";
const sceneFile = join(projectDir, scenePath);

function locate(envName, explicit, name) {
  if (explicit) return resolve(explicit);
  if (process.env[envName]) return resolve(process.env[envName]);
  for (const profile of ["debug", "release"]) {
    const c = join(repoRoot, "target", profile, name);
    if (existsSync(c)) return c;
  }
  fail(`${name} not found; build with bld rust cargo build or set ${envName}`);
}
const cliPath = locate("EDITOR_SCENE_CLI", opt("--cli", null), "editor-scene-cli");
const playScenePath = locate("PLAY_SCENE", opt("--play-scene", null), "play-scene");

const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const log = (n, d) => console.log(`TASK558CLI[${n}] ` + JSON.stringify(d));
function fail(m) { log("FAIL", { message: m }); process.exit(1); }
function check(c, label) { if (!c) fail(`ASSERT FAILED: ${label}`); log("PASS", { label }); }

function run(bin, argv) {
  const t0 = performance.now();
  const r = spawnSync(bin, argv, { encoding: "utf8" });
  const ms = Math.round(performance.now() - t0);
  return { status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "", ms };
}
function runJson(label, bin, argv) {
  const r = run(bin, argv);
  let parsed = null;
  for (const line of r.stdout.split("\n")) {
    try { parsed = JSON.parse(line); break; } catch { /* keep looking */ }
  }
  log(label, { ms: r.ms, exit: r.status, envelope: parsed });
  if (r.status !== 0 || parsed?.ok !== true) {
    fail(`${label} failed: exit=${r.status} stderr=${r.stderr.slice(0, 400)}`);
  }
  return parsed;
}

// Spec (mirrors the retired build.mjs / rust-consumer lumi.rs): id -> [Name, x, y, clip, extraCheck]
const SPEC = {
  lumi: ["Player", -320, 0, "reposo"],
  suelo: ["Ground", 0, -40, "tierra"],
  plataforma_1: ["PlatformA", -180, 80, "plataforma"],
  plataforma_2: ["PlatformB", 0, 120, "plataforma"],
  plataforma_3: ["PlatformC", 180, 80, "plataforma"],
  semilla_1: ["Pickup", -160, 0, "semilla"],
  semilla_2: ["Pickup", -40, 40, "semilla"],
  semilla_3: ["Pickup", 120, 40, "semilla"],
  guardian: ["Enemy", 240, 0, "enemigo"],
  puerta: ["Goal", 320, 40, "puerta"],
};
const comp = (e, typeId) =>
  (e.components ?? []).find((c) => c.type_id === typeId)?.values;

log("setup", { projectDir, sceneFile, cliPath, playScenePath });
check(existsSync(sceneFile), "exact scene file exists");

const meta = runJson("cli.get", cliPath, [
  "get", "--project-dir", projectDir, "--path", scenePath,
]);
check(meta.entity_count === 10, "CLI get reports 10 entities");
const fileSha = sha256(readFileSync(sceneFile));
log("hashes", { scene_sha256: fileSha, revision: meta.revision });
check(meta.revision === fileSha, "CLI revision equals stored file sha256");

const open1 = runJson("cli.open#1", cliPath, [
  "open", "--project-dir", projectDir, "--path", scenePath,
]);
const open2 = runJson("cli.open#2", cliPath, [
  "open", "--project-dir", projectDir, "--path", scenePath,
]);
const scene = open1.scene;
check(
  JSON.stringify(scene) === JSON.stringify(open2.scene),
  "two CLI reopens return identical documents (ids preserved)",
);
check(scene.scene_id === "el-despertar", "scene_id is el-despertar");
const byId = new Map((scene.entities ?? []).map((e) => [e.id, e]));
check(
  JSON.stringify([...byId.keys()].sort()) === JSON.stringify(Object.keys(SPEC).sort()),
  "entity ids match spec exactly",
);
for (const [id, [name, x, y, clip]] of Object.entries(SPEC)) {
  const e = byId.get(id);
  const t = comp(e, "editor.Transform2D")?.translation;
  const sprite = comp(e, "editor.Sprite2D");
  const nm = comp(e, "editor.Name")?.name;
  if (!(nm === name && t?.x === x && t?.y === y
    && sprite?.asset === "lumi.png" && sprite?.clip === clip)) {
    fail(`spec mismatch for ${id}: ${JSON.stringify({ nm, t, sprite })}`);
  }
}
log("PASS", { label: "all roles/names/positions/sprite refs/clips match spec" });
const lumiPc = comp(byId.get("lumi"), "game.PlayerController");
check(lumiPc?.speed === 200 && lumiPc?.jump_force === 400, "lumi PlayerController 200/400");
const patrol = comp(byId.get("guardian"), "game.EnemyPatrol");
check(patrol?.speed === 60 && patrol?.patrol_range === 120, "guardian EnemyPatrol 60/120");
log("PASS", { label: "gameplay components match spec (rules carriers)" });

const listed = runJson("cli.entity-list", cliPath, [
  "entity-list", "--project-dir", projectDir, "--path", scenePath,
]);
const listedIds = (listed.entities ?? listed.entity_ids ?? []).map(
  (e) => (typeof e === "string" ? e : (e.entity_id ?? e.id)),
);
log("cli.entity-list.ids", { listedIds });
check(
  [...listedIds].sort().join(",") === Object.keys(SPEC).sort().join(","),
  "entity-list ids match spec",
);

const assetsCheck = (() => {
  const png = readFileSync(join(projectDir, "resources/lumi.png"));
  const arte = readFileSync(join(repoRoot, "examples/lumi/arte/lumi.png"));
  const sidecar = JSON.parse(readFileSync(
    join(projectDir, "resources/lumi.png.meta.json"), "utf8",
  ));
  return { pngSha: sha256(png), arteSha: sha256(arte), sidecar };
})();
log("art", assetsCheck);
check(assetsCheck.pngSha === assetsCheck.arteSha, "stored lumi.png == arte/lumi.png");
check(
  assetsCheck.sidecar.mime_type === "image/png"
    && assetsCheck.sidecar.size_bytes === readFileSync(join(projectDir, "resources/lumi.png")).length,
  "lumi.png sidecar consistent",
);

// ── Play the exact file through the product binary ─────────────────
const R = (n) => Array.from({ length: n }, () => "R").join(",");
function play(label, tokens, expectExit, expectOutcome) {
  const r = run(playScenePath, [
    "--scene", sceneFile, "--inputs", tokens,
  ]);
  const lines = (r.stdout + r.stderr).split("\n").filter((l) => l.trim());
  const resultLine = lines.find((l) => l.startsWith("RESULT"));
  log(`play-scene.${label}`, { ms: r.ms, exit: r.status, lines });
  if (resultLine === undefined) fail(`${label}: no RESULT line`);
  check(r.status === expectExit, `${label} exit=${expectExit} (got ${r.status})`);
  check(
    resultLine.includes(`outcome=${expectOutcome}`),
    `${label} outcome=${expectOutcome}`,
  );
  return resultLine;
}
const WIN = `${R(12)},RJ,${R(18)}`;
play("win", WIN, 0, "win");
play("lose-enemy", R(45), 1, "lose_enemy");
play("incomplete-1of3-at-door", `${R(25)},RJ,${R(8)}`, 2, "playing");
play("restart-then-win", `${R(45)},RESTART,${WIN}`, 0, "win");

log("SUMMARY", {
  projectDir, scene_sha256: fileSha, revision: meta.revision,
});
console.log("TASK558 CLI VERIFY PASS");
