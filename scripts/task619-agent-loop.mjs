#!/usr/bin/env node
/**
 * TASK-619 (QA-02) — agent lane of the create -> play -> correct ->
 * export loop, as one small reproducible case.
 *
 * Drives only public agent surfaces over a throwaway project:
 *   crear:    editor-scene-cli create + entity-create (Player/Ground/
 *             Pickup/Goal, minimal platformer by entity names)
 *   jugar:    play-scene with scripted inputs (must reach WIN)
 *   corregir: component-set-field moves Goal away; the same inputs
 *             must then NOT win (effect observed, not assumed)
 *   exportar: attempts BSN emission on the public agent surface.
 *             No scene-cli subcommand emits .bsn in this revision
 *             (emission lives in editor-bevy, consumed by the GUI
 *             export dialog and the ignored Rust regenerator test),
 *             so this lane reports BLOCKED with the cause instead
 *             of counting a block as success (TASK-619 AC3).
 *
 * Usage:
 *   node scripts/task619-agent-loop.mjs [--repo <dir>] [--keep]
 * Exit: 0 = loop PASS with export BLOCKED declared (honest partial);
 *       1 = a crear/jugar/corregir step failed (real failure);
 *       2 = missing binary (build first, see below).
 * Binaries (never rebuilt here): target/debug/editor-scene-cli and
 * target/debug/play-scene. Build: bld rust cargo build
 * --bin editor-scene-cli --bin play-scene
 * Output: one TASK619AGENT[...] JSON line per step + a summary line.
 * Time: per-step wall ms (spawn+run); run twice for cold/hot.
 */
import { spawnSync } from "node:child_process";
import { mkdtempSync, rmSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const REPO = resolve(opt("--repo", join(import.meta.dirname, "..")));
const KEEP = args.includes("--keep");
const CLI = join(REPO, "target/debug/editor-scene-cli");
const PLAY = join(REPO, "target/debug/play-scene");

function log(step, data) {
  console.log(`TASK619AGENT[${step}] ` + JSON.stringify(data));
}
function run(bin, argv) {
  const t0 = Date.now();
  const r = spawnSync(bin, argv, { encoding: "utf8", timeout: 60_000 });
  const ms = Date.now() - t0;
  let json = null;
  try { json = JSON.parse((r.stdout ?? "").trim().split("\n").pop() ?? ""); } catch { /* stdout may be human text */ }
  return { ms, status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "", json };
}

if (!existsSync(CLI) || !existsSync(PLAY)) {
  log("missing-binary", { cli: existsSync(CLI), play: existsSync(PLAY) });
  process.exit(2);
}

const proj = mkdtempSync(join(tmpdir(), "task619-agent-"));
const steps = [];
const step = (name, ok, data) => { steps.push({ name, ok }); log(name, data); };
let failed = false;
try {
  const P = ["--project-dir", proj, "--path", "scenes/main.scene.json"];
  let r = run(CLI, ["create", ...P, "--scene-id", "main", "--name", "Main"]);
  step("crear-scene", r.status === 0 && r.json?.ok === true, { ms: r.ms, exit: r.status, revision: r.json?.revision?.slice(0, 8) });
  if (r.status !== 0) failed = true;

  const T = (x) => ({ type_id: "editor.Transform2D", values: { translation: { x, y: 0 } } });
  const mk = (id, name, comps) =>
    run(CLI, ["entity-create", ...P, "--id", id, "--name", name, "--components", JSON.stringify(comps)]);
  r = mk("player", "Player", [T(0), { type_id: "game.PlayerController", values: {} }]);
  step("crear-player", r.status === 0, { ms: r.ms, exit: r.status });
  r = mk("ground", "Ground", [T(0)]);
  step("crear-ground", r.status === 0, { ms: r.ms, exit: r.status });
  r = mk("pickup_1", "Pickup", [T(50)]);
  step("crear-pickup", r.status === 0, { ms: r.ms, exit: r.status });
  r = mk("goal", "Goal", [T(100)]);
  step("crear-goal", r.status === 0, { ms: r.ms, exit: r.status });
  if (steps.some((s) => !s.ok)) failed = true;

  const scene = join(proj, "scenes/main.scene.json");
  r = run(PLAY, ["--scene", scene, "--inputs", "R,R,R,R"]);
  const won = r.status === 0 && /outcome=win/.test(r.stdout);
  step("jugar-win", won, { ms: r.ms, exit: r.status, result: (r.stdout.match(/RESULT.*/) ?? [""])[0] });
  if (!won) failed = true;

  r = run(CLI, ["component-set-field", ...P, "--entity-id", "goal",
    "--type-id", "editor.Transform2D", "--field-path", "translation.x", "--value", "500"]);
  step("corregir-set-field", r.status === 0 && r.json?.old_value === 100,
    { ms: r.ms, exit: r.status, old: r.json?.old_value });
  if (r.status !== 0) failed = true;

  r = run(PLAY, ["--scene", scene, "--inputs", "R,R,R,R"]);
  const notWon = /outcome=playing/.test(r.stdout);
  step("corregir-replay-not-win", notWon, { ms: r.ms, exit: r.status, result: (r.stdout.match(/RESULT.*/) ?? [""])[0] });
  if (!notWon) failed = true;

  // Export attempt on the public agent surface. BLOCKED (not FAIL of
  // the loop, not success): no subcommand emits .bsn; the error text
  // is captured verbatim as the friction evidence.
  r = run(CLI, ["bsn-export", ...P, "--out", join(proj, "main.bsn")]);
  const blocked = r.status !== 0 && /unexpected argument|unknown|unrecognized|error/i.test(r.stdout + r.stderr);
  step("exportar-bsn", false, {
    ms: r.ms, exit: r.status, status: blocked ? "BLOCKED" : "FAIL",
    cause: blocked
      ? "no public agent subcommand emits .bsn (editor-scene-cli has no bsn-export; emission lives in editor-bevy bsn_export, consumed by GUI dialog + ignored Rust regenerator). Owner: game_build/BSN surface (TASK-598 lane), outside TASK-619 reserve."
      : (r.stdout + r.stderr).trim().slice(0, 300),
  });
} finally {
  if (!KEEP) rmSync(proj, { recursive: true, force: true });
}
const exportStep = steps.find((s) => s.name === "exportar-bsn");
log("summary", {
  verdict: failed ? "FAIL" : "PARTIAL",
  failedSteps: steps.filter((s) => !s.ok && s.name !== "exportar-bsn").map((s) => s.name),
  export: exportStep ? "BLOCKED" : "NOT_RUN",
  kept: KEEP ? proj : null,
});
process.exit(failed ? 1 : 0);
