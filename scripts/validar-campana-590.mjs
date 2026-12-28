#!/usr/bin/env node
/**
 * validar-campana-590.mjs — TASK-590 (PG-15 R16) campaign validator.
 *
 * Validates the eight gravity-profile Lumi levels
 * (examples/lumi/campana/gravedad/project) over four routes in the
 * SAME exported package (build TASK-580 + export TASK-582), with no
 * external campaign runner (the TASK-569 run-campana.mjs stays for
 * the historical campaign only):
 *
 *   play_scene play-scene --scene --script (shared loader bundle;
 *            CLI binary route — historical name "play_scene" retired TASK-629,
 *            this route never used the TypeScript SDK package)
 *   replay   play-window --headless --scene --script (dev binary)
 *   paquete  packaged player (from the exported tar) per-level
 *            --headless replay + in-engine --campaign chain
 *            (TASK-583 CampaignRunner: CAMPAIGN_ADVANCE lines,
 *            progress saved outside the package)
 *   ventana  native window probe (timeout-alive) on the launcher
 *            and a mid-campaign window launch
 *
 * Play/preview GUI by a human is NOT_RUN here; declared automated
 * equivalent per TASK-590 delegation: tick inputs through the
 * shared systems (play_scene/replay/paquete routes) + window probe, plus
 * the prebuilt shared_gameplay_preview test binary when present
 * (the preview Play chain parity pinned by TASK-576/578).
 *
 * AC3 probes on the packaged player (nivel-1): enemy death
 * (lose_enemy), locked door without every seed (playing at the
 * goal with score<total), restart token, jump observed in trace.
 * Resource-change invalidation: a mutated copy of nivel-3 (one
 * pickup moved off its platform) must diverge while the untouched
 * nivel-1 evidence stays identical.
 *
 * Usage:
 *   node scripts/validar-campana-590.mjs [--skip-package]
 *        [--project <dir>] [--work <dir>] [--keep]
 *        [--out <evidence.json>] [--window-seconds <n>]
 *
 * Binaries: target/debug/play-scene and play-window (build with
 * `bld rust cargo build -p editor-bevy --bin play-scene --bin play-window`);
 * package template: first of release/debug play-window whose
 * --help answers --campaign (recorded with its SHA-256).
 *
 * Accreditation hardening (TASK-599, L17-02 R22): a route is PASS
 * only with PRIMARY executed evidence — declared RESULT (win,
 * full score, ticks>0) AND observed trace (non-empty, one tick
 * line per declared tick, pickup contact events, jump apex) from
 * the recorded Player binary SHA over the recorded scene/script
 * SHAs. A route never attempted is NOT_RUN, an attempted route
 * without that evidence is FAIL; the two are counted separately
 * and neither is ever folded into PASS. A timeout-alive window
 * records liveness only (NOT_RUN for interaction): timeout never
 * accredits interaction. The aggregate verdict is PASS only when
 * every surface executed PASS; any NOT_RUN surface (paquete
 * skipped, intact package without shipped scripts, window
 * interaction, preview chain absent) makes it PARTIAL, and any
 * failure makes it FAIL. Exit 0 = PASS; exit 1 = FAIL or PARTIAL
 * (first_failure recorded when FAIL). The packaged route records
 * the intact package (chain before any script is copied in) apart
 * from the hash-verified copied-scripts copy. Load snapshots
 * (stable entity ids + transform/collider, hashed from the loaded
 * scene before any tick) attribute deliberate mutations to the
 * exact entity. Only controls actually exercised in this run are
 * published as observed.
 * Evidence JSON always written (default:
 * examples/lumi/campana/gravedad/resultados-590.json).
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync,
  rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");
const BRIDGE = join(repoRoot, "examples/lumi/campana/gravedad");
const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const PROJECT = resolve(opt("--project", join(BRIDGE, "project")));
const has = (name) => args.includes(name);
const OUT = resolve(opt("--out", join(BRIDGE, "resultados-590.json")));
const WINDOW_SECONDS = Number(opt("--window-seconds", "6"));
const startedAt = new Date().toISOString();
const startedMs = Date.now();

const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");
const sha256File = (p) => sha256(readFileSync(p));
const short = (h) => (h ? h.slice(0, 12) : "—");

function run(cmd, cmdArgs, opts = {}) {
  const t0 = Date.now();
  const r = spawnSync(cmd, cmdArgs, {
    encoding: "utf8",
    timeout: opts.timeoutMs ?? 180_000,
    env: opts.env ?? process.env,
    cwd: opts.cwd ?? repoRoot,
    maxBuffer: 64 * 1024 * 1024,
  });
  return {
    exit: r.status,
    stdout: r.stdout ?? "",
    stderr: r.stderr ?? "",
    ms: Date.now() - t0,
    error: r.error ? String(r.error.message ?? r.error) : null,
  };
}
function parseResult(stdout) {
  const line = stdout.split("\n").find((l) => l.startsWith("RESULT "));
  if (!line) return null;
  const fields = {};
  for (const part of line.slice("RESULT ".length).split(" ")) {
    const i = part.indexOf("=");
    if (i > 0) fields[part.slice(0, i)] = part.slice(i + 1);
  }
  return { line, ...fields };
}
const traceLines = (stdout) =>
  stdout.split("\n").filter((l) => l.startsWith("tick=") || l.startsWith("restart"));
function firstDivergence(a, b) {
  const n = Math.max(a.length, b.length);
  for (let i = 0; i < n; i++) if (a[i] !== b[i]) return { index: i, a: a[i] ?? null, b: b[i] ?? null };
  return null;
}
const normResult = (r) =>
  r ? `outcome=${r.outcome} score=${r.score} ticks=${r.ticks} player=${r.player}` : "RESULT_ABSENT";

/* ---------- TASK-599 primary-evidence helpers ---------- */
// A RESULT line is only a declaration. Victory is OBSERVED only
// when the run also emits one trace tick line per declared tick
// (all > 0), reaches full score in the trace, and contacts every
// pickup (score increments in the trace). A receipt at zero
// steps certifies nothing (AC5).
const intTicks = (r) => {
  const n = Number.parseInt(r?.ticks ?? "", 10);
  return Number.isFinite(n) ? n : null;
};
const scorePair = (s) => {
  const m = String(s ?? "").match(/^(\d+)\/(\d+)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
};
function tracePlayerY(line) {
  const m = line.match(/player=\([^,]+,(-?[\d.]+)\)/);
  return m ? Number(m[1]) : null;
}
function tracePlayerX(line) {
  const m = line.match(/player=\((-?[\d.]+),/);
  return m ? Number(m[1]) : null;
}
function traceScore(line) {
  const m = line.match(/score=(\d+)\/(\d+)/);
  return m ? [Number(m[1]), Number(m[2])] : null;
}
function primaryEvidence(result, traces) {
  const ticks = tickLinesCount(traces);
  let apex = null;
  let pickupEvents = 0;
  let prev = null;
  let finalScore = null;
  for (const l of traces) {
    const y = tracePlayerY(l);
    if (y !== null) apex = apex === null ? y : Math.max(apex, y);
    const s = traceScore(l);
    if (s) {
      if (prev !== null && s[0] > prev) pickupEvents += s[0] - prev;
      prev = s[0];
      finalScore = s;
    }
  }
  const declared = intTicks(result);
  const pair = scorePair(result?.score);
  const fullScore = Boolean(pair && pair[1] > 0 && pair[0] === pair[1]);
  const declaredWin = result?.outcome === "win" && fullScore;
  const traceConsumed =
    declared !== null && declared > 0 && ticks === declared && finalScore !== null &&
    finalScore[0] === finalScore[1] && pickupEvents >= (pair ? pair[1] : 0);
  return {
    declared_outcome: result?.outcome ?? null,
    declared_score: result?.score ?? null,
    declared_ticks: declared,
    trace_tick_lines: ticks,
    trace_consumed: traceConsumed,
    pickup_contact_events: pickupEvents,
    apex_y: apex,
    // Observed victory = declaration AND consumed trace agree.
    victory_observed: Boolean(declaredWin && traceConsumed),
  };
}
function tickLinesCount(traces) {
  return traces.filter((l) => l.startsWith("tick=")).length;
}
// Load snapshot (AC4): stable entity ids with transform and
// PlatformCollider values, taken from the exact scene bytes a
// route loads (its SHA-256 is the route source), before any tick
// of this validator runs.
function loadSnapshot(scenePath) {
  const doc = JSON.parse(readFileSync(scenePath, "utf8"));
  const byId = {};
  for (const e of [...doc.entities].sort((a, b) => String(a.id).localeCompare(String(b.id)))) {
    let t = null;
    let col = null;
    for (const c of e.components ?? []) {
      if (c.type_id === "editor.Transform2D") t = c.values?.translation ?? null;
      if (c.type_id === "game.PlatformCollider") col = c.values ?? null;
    }
    byId[e.id] = { t, col };
  }
  return {
    byId,
    sha256: sha256(JSON.stringify(byId)),
    entity_count: Object.keys(byId).length,
    entity_ids: Object.keys(byId),
  };
}
const diffSnapshotIds = (a, b) =>
  a.entity_ids.filter((id) => JSON.stringify(a.byId[id]) !== JSON.stringify(b.byId[id]))
    .concat(b.entity_ids.filter((id) => !(id in a.byId))).sort();
const scriptTokens = (text) => {
  const out = new Set();
  for (const raw of text.split(/[\s,]+/)) {
    const t = raw.trim().toUpperCase();
    if (t && !t.startsWith("#")) out.add(t === "NONE" || t === "-" ? "." : t);
  }
  return out;
};
const CANONICAL_CONTROLS = ["L", "R", "J", "RJ", "LJ", ".", "RESTART"];

/* ---------- setup ---------- */
const catalog = JSON.parse(readFileSync(join(PROJECT, "campana.json"), "utf8"));
const levelIds = catalog.levels.map((l) => l.id);
const PLAY_SCENE = process.env.PLAY_SCENE_BIN ?? join(repoRoot, "target/debug/play-scene");
const PLAY_WINDOW = process.env.PLAY_WINDOW_BIN ?? join(repoRoot, "target/debug/play-window");
for (const [name, p] of [["play-scene", PLAY_SCENE], ["play-window", PLAY_WINDOW]]) {
  if (!existsSync(p)) {
    console.error(`validar-590: falta ${name} en ${p}\ncompila: bld rust cargo build -p editor-bevy --bin play-scene --bin play-window`);
    process.exit(2);
  }
}
function pickTemplate() {
  const candidates = [
    join(repoRoot, "target/release/play-window"),
    join(repoRoot, "target/debug/play-window"),
  ];
  for (const c of candidates) {
    if (!existsSync(c)) continue;
    const probe = spawnSync(c, ["--help"], { encoding: "utf8", timeout: 30_000 });
    if ((probe.stdout ?? "").includes("--campaign")) return c;
  }
  return null;
}
const OWN_WORK = !has("--work");
const WORK = resolve(opt("--work", mkdtempSync(join(tmpdir(), "validar590-"))));
mkdirSync(WORK, { recursive: true });
const cleanup = () => { if (OWN_WORK && !has("--keep")) rmSync(WORK, { recursive: true, force: true }); };
process.on("exit", cleanup);

const evidence = {
  tool: "scripts/validar-campana-590.mjs",
  task: "TASK-590 (+TASK-599 hardening)",
  started_at: startedAt,
  git_head: null,
  project: PROJECT,
  binaries: {},
  levels: {},
  package: null,
  probes: {},
  mutation_check: null,
  collider_mutation_check: null,
  controls: null,
  preview_chain_test: null,
  window: {},
  summary: null,
  first_failure: null,
  verdict: "FAIL",
};
{
  const g = run("git", ["rev-parse", "--short", "HEAD"]);
  evidence.git_head = g.exit === 0 ? g.stdout.trim() : "unknown";
  evidence.binaries.play_scene = { path: PLAY_SCENE, sha256: sha256File(PLAY_SCENE) };
  evidence.binaries.play_window_dev = { path: PLAY_WINDOW, sha256: sha256File(PLAY_WINDOW) };
}
function fail(level, route, detail) {
  if (!evidence.first_failure) evidence.first_failure = { level, route, detail };
}
const levelScene = (id) => join(PROJECT, "scenes", `${id}.scene.json`);
const levelScript = (id) => join(PROJECT, "scripts", `${id}.win.txt`);
const loadSnapshots = {};
for (const id of levelIds) {
  const snap = loadSnapshot(levelScene(id));
  loadSnapshots[id] = snap;
  evidence.levels[id] = {
    scene_sha256: sha256File(levelScene(id)),
    script_sha256: sha256File(levelScript(id)),
    // AC4: load data by stable entity id, recorded before tick 1.
    load_snapshot: {
      sha256: snap.sha256, entity_count: snap.entity_count,
      entity_ids: snap.entity_ids, recorded_before_first_tick: true,
      source_scene_sha256: sha256File(levelScene(id)),
    },
    routes: {},
  };
}
function runRoute(level, routeName, cmd, cmdArgs, meta = {}) {
  const r = run(cmd, cmdArgs);
  const result = parseResult(r.stdout);
  const traces = traceLines(r.stdout);
  const ev = primaryEvidence(result, traces);
  // PASS requires declared victory corroborated by the consumed
  // trace (AC2/AC5); anything attempted without it is FAIL.
  let status = "PASS";
  let statusReason = null;
  if (r.exit !== 0) { status = "FAIL"; statusReason = `exit=${r.exit} != 0`; }
  else if (!ev.victory_observed) {
    status = "FAIL";
    statusReason = `victoria no observada: declared=${ev.declared_outcome}/${ev.declared_score} ticks=${ev.declared_ticks} trace_tick_lines=${ev.trace_tick_lines} trace_consumed=${ev.trace_consumed} pickup_contacts=${ev.pickup_contact_events}`;
  }
  const rec = {
    status, status_reason: statusReason,
    player_sha256: meta.playerSha256 ?? null,
    player_path: meta.playerPath ?? cmd,
    source: meta.source ?? null,
    exit: r.exit, ms: r.ms, result: normResult(result),
    declared_outcome: ev.declared_outcome,
    victory_observed: ev.victory_observed,
    primary_evidence: ev,
    result_sha256: result ? sha256(result.line.split(" scene=")[0]) : null,
    trace_sha256: sha256(traces.join("\n")),
    trace_first: traces[0] ?? null, trace_last: traces.at(-1) ?? null,
    error: r.error, stderr_tail: r.stderr.trim().slice(-300) || null,
  };
  evidence.levels[level].routes[routeName] = rec;
  return { rec, result, traces, raw: r };
}
function expectWin(level, routeName, rec) {
  if (rec.status !== "PASS") {
    fail(level, routeName, `expected observed win, got status=${rec.status} ${rec.status_reason ?? ""} result=${rec.result}`);
  }
  return rec.status === "PASS";
}
const notRunRoute = (level, routeName, cause, meta = {}) => {
  const rec = {
    status: "NOT_RUN", status_reason: cause,
    player_sha256: meta.playerSha256 ?? null,
    player_path: meta.playerPath ?? null, source: meta.source ?? null,
    exit: null, ms: null, result: null, declared_outcome: null,
    victory_observed: false, primary_evidence: null,
    result_sha256: null, trace_sha256: null, trace_first: null,
    trace_last: null, error: null, stderr_tail: null,
  };
  evidence.levels[level].routes[routeName] = rec;
  return rec;
};

/* ---------- routes over repo content: play_scene (CLI) + replay ---------- */
const observedControls = new Set();
console.log(`validar-590: ${levelIds.length} niveles · work=${WORK}`);
for (const id of levelIds) {
  for (const t of scriptTokens(readFileSync(levelScript(id), "utf8"))) observedControls.add(t);
  const src = { scene_sha256: evidence.levels[id].scene_sha256, script_sha256: evidence.levels[id].script_sha256 };
  const playRun = runRoute(id, "play_scene", PLAY_SCENE,
    ["--scene", levelScene(id), "--script", levelScript(id), "--trace"],
    { playerSha256: evidence.binaries.play_scene.sha256, playerPath: PLAY_SCENE, source: src });
  expectWin(id, "play_scene", playRun.rec);
  const replay = runRoute(id, "replay", PLAY_WINDOW,
    ["--headless", "--scene", levelScene(id), "--script", levelScript(id), "--trace"],
    { playerSha256: evidence.binaries.play_window_dev.sha256, playerPath: PLAY_WINDOW, source: src });
  expectWin(id, "replay", replay.rec);
  // AC2: non-empty traces compared line by line; first divergent
  // step published. Empty traces never compare equal-to-pass.
  if (playRun.traces.length === 0 || replay.traces.length === 0) {
    fail(id, "play_vs_replay", `traza vacía: play_lines=${playRun.traces.length} replay_lines=${replay.traces.length}`);
  }
  const div = firstDivergence(playRun.traces, replay.traces);
  evidence.levels[id].play_vs_replay_trace_divergence = div;
  if (div) fail(id, "play_vs_replay", `trace divergence at line ${div.index}: play_scene=${div.a} replay=${div.b}`);
  if (normResult(playRun.result) !== normResult(replay.result)) {
    fail(id, "play_vs_replay_result", `play_scene=${normResult(playRun.result)} replay=${normResult(replay.result)}`);
  }
  for (const [routeName, runObj] of [["play_scene", playRun], ["replay", replay]]) {
    const ev = runObj.rec.primary_evidence;
    const jumpOk = ev.apex_y !== null && ev.apex_y > -160; // spawn -244; apex ~-93..-100
    evidence.levels[id].routes[routeName].jump_observed = jumpOk;
    if (!jumpOk) fail(id, `${routeName}-jump`, `sin salto observado en la traza (${routeName} apex_y=${ev.apex_y})`);
  }
  evidence.levels[id].jump_apex_y = playRun.rec.primary_evidence.apex_y;
  evidence.levels[id].jump_observed = evidence.levels[id].routes.play_scene.jump_observed;
  evidence.levels[id].pickup_contact_events = playRun.rec.primary_evidence.pickup_contact_events;
  console.log(`validar-590 ${id}: play_scene=${playRun.rec.status} replay=${replay.rec.status} ${normResult(playRun.result)} div=${div ? div.index : "none"}`);
}

/* ---------- AC3: resource change invalidates only its level ---------- */
{
  const mutScene = join(WORK, "mutated-nivel-3.scene.json");
  cpSync(levelScene("nivel-3"), mutScene);
  const doc = JSON.parse(readFileSync(mutScene, "utf8"));
  for (const e of doc.entities) {
    if (e.id === "pickup_1") {
      for (const c of e.components) {
        if (c.type_id === "editor.Transform2D") c.values.translation.x = -500;
      }
    }
  }
  writeFileSync(mutScene, JSON.stringify(doc, null, 2) + "\n");
  const base3 = evidence.levels["nivel-3"].routes.play_scene.result;
  const mut = run(PLAY_SCENE, ["--scene", mutScene, "--script", levelScript("nivel-3")]);
  const mutResult = parseResult(mut.stdout);
  const again1 = run(PLAY_SCENE, ["--scene", levelScene("nivel-1"), "--script", levelScript("nivel-1")]);
  const again1Result = normResult(parseResult(again1.stdout));
  const okMut = normResult(mutResult) !== base3 && mutResult?.outcome === "playing" && mutResult?.score === "3/4";
  const okOther = again1Result === evidence.levels["nivel-1"].routes.play_scene.result;
  // AC4: the load-snapshot diff must name exactly the mutated
  // entity (pickup_1), not merely change some outcome somewhere.
  const mutSnap = loadSnapshot(mutScene);
  const mutDiff = diffSnapshotIds(loadSnapshots["nivel-3"], mutSnap);
  const attributed = mutDiff.length === 1 && mutDiff[0] === "pickup_1";
  evidence.mutation_check = {
    mutated: "nivel-3 pickup_1 x -380 -> -500 (off its platform)",
    baseline: base3,
    mutated_result: normResult(mutResult),
    mutated_exit: mut.exit,
    mutated_ticks: intTicks(mutResult),
    load_snapshot_diff_entities: mutDiff,
    attributed_entity: attributed ? "pickup_1" : null,
    other_level_unchanged: "nivel-1",
    other_level_result_same: okOther,
    status: okMut && okOther && attributed ? "PASS" : "FAIL",
    verdict: okMut && okOther && attributed ? "PASS (solo nivel-3 diverge, atribuido a pickup_1)" : "FAIL",
  };
  if (!(okMut && okOther && attributed)) fail("nivel-3", "mutation", `mut=${normResult(mutResult)} other_same=${okOther} diff=${mutDiff.join(",")}`);
  console.log(`validar-590 mutation: ${evidence.mutation_check.verdict}`);
}

/* ---------- AC4: deliberate collider change names its entity ---------- */
{
  const mutColliderScene = join(WORK, "mutated-collider-nivel-1.scene.json");
  cpSync(levelScene("nivel-1"), mutColliderScene);
  const doc = JSON.parse(readFileSync(mutColliderScene, "utf8"));
  let from = null;
  for (const e of doc.entities) {
    if (e.id === "player") {
      for (const c of e.components) {
        if (c.type_id === "game.PlatformCollider") { from = c.values.half_width; c.values.half_width = 24; }
      }
    }
  }
  writeFileSync(mutColliderScene, JSON.stringify(doc, null, 2) + "\n");
  const snapDiff = diffSnapshotIds(loadSnapshots["nivel-1"], loadSnapshot(mutColliderScene));
  const attributed = snapDiff.length === 1 && snapDiff[0] === "player" && from === 16;
  // Consume real: the mutated scene actually runs to a RESULT.
  const mutRun = runRoute("nivel-1", "play_collider_mutation", PLAY_SCENE,
    ["--scene", mutColliderScene, "--script", levelScript("nivel-1"), "--trace"],
    { playerSha256: evidence.binaries.play_scene.sha256, playerPath: PLAY_SCENE,
      source: { scene_sha256: sha256File(mutColliderScene), script_sha256: evidence.levels["nivel-1"].script_sha256, mutated: true } });
  delete evidence.levels["nivel-1"].routes.play_collider_mutation;
  const executed = intTicks(mutRun.result) !== null && intTicks(mutRun.result) > 0;
  evidence.collider_mutation_check = {
    mutated: "nivel-1 player game.PlatformCollider.half_width 16 -> 24",
    diff_entities: snapDiff,
    attributed_entity: attributed ? "player" : null,
    attributed,
    mutated_result: normResult(mutRun.result),
    mutated_ticks: intTicks(mutRun.result),
    executed,
    status: attributed && executed ? "PASS" : "FAIL",
  };
  if (!(attributed && executed)) {
    fail("nivel-1", "collider-mutation", `diff=${snapDiff.join(",")} attributed=${attributed} executed=${executed} result=${normResult(mutRun.result)}`);
  }
  console.log(`validar-590 collider-mutation: ${evidence.collider_mutation_check.status} diff=${snapDiff.join(",")}`);
}

/* ---------- package route: build + export + in-package play ---------- */
let PKG = null, SLUG = null;
if (!has("--skip-package")) {
  const template = pickTemplate();
  if (!template) {
    fail(null, "package", "no play-window template answers --campaign (build release or debug play-window)");
  } else {
    evidence.binaries.package_template = { path: template, sha256: sha256File(template) };
    const buildDir = join(WORK, "build");
    const tarPath = join(WORK, "juego.tar.gz");
    const build = run("bash", ["scripts/build-game.sh", "build",
      "--project-dir", PROJECT, "--out", buildDir, "--template", template], { timeoutMs: 600_000 });
    const buildInfoPath = join(buildDir, "BUILD-INFO.json");
    if (build.exit !== 0 || !existsSync(buildInfoPath)) {
      fail(null, "package-build", `exit=${build.exit} tail=${(build.stdout + build.stderr).trim().slice(-400)}`);
    } else {
      const buildInfo = JSON.parse(readFileSync(buildInfoPath, "utf8"));
      SLUG = buildInfo.executable;
      const cliBin = join(repoRoot, "target/debug/editor-build-cli");
      const env = { ...process.env, ...(existsSync(cliBin) ? { BEVY2D_BUILD_CLI: cliBin } : {}) };
      const exp = run("bash", ["scripts/export-game.sh", "export", "--build-dir", buildDir, "--out", tarPath], { timeoutMs: 600_000, env });
      const ver = existsSync(tarPath)
        ? run("bash", ["scripts/export-game.sh", "verify", "--tar", tarPath], { timeoutMs: 300_000, env }) : null;
      evidence.package = {
        template: template, slug: SLUG,
        build_info_sha256: sha256File(buildInfoPath),
        build_exit: build.exit, export_exit: exp.exit,
        verify_exit: ver?.exit ?? null,
        verify_json: ver?.stdout.trim().slice(0, 400) ?? null,
        tar_sha256: existsSync(tarPath) ? sha256File(tarPath) : null,
        player_sha256: existsSync(join(buildDir, "player")) ? sha256File(join(buildDir, "player")) : null,
        launcher_sha256: existsSync(join(buildDir, SLUG)) ? sha256File(join(buildDir, SLUG)) : null,
        start_scene: buildInfo.start_scene ?? null,
      };
      if (exp.exit !== 0 || ver?.exit !== 0) {
        fail(null, "package-export", `export=${exp.exit} verify=${ver?.exit} tail=${(exp.stdout + exp.stderr).trim().slice(-400)}`);
      } else {
        const extractRoot = join(WORK, "extract pkg (590)");
        mkdirSync(extractRoot, { recursive: true });
        const untar = run("tar", ["-xzf", tarPath, "-C", extractRoot], { timeoutMs: 300_000 });
        const findInfo = (dir, depth) => {
          if (depth > 3) return null;
          for (const e of readdirSync(dir, { withFileTypes: true })) {
            const p = join(dir, e.name);
            if (e.isFile() && e.name === "BUILD-INFO.json") return dir;
            if (e.isDirectory()) { const f = findInfo(p, depth + 1); if (f) return f; }
          }
          return null;
        };
        PKG = untar.exit === 0 ? findInfo(extractRoot, 0) : null;
        if (!PKG) {
          fail(null, "package-extract", `tar exit=${untar.exit} tail=${untar.stderr.slice(-300)}`);
        } else {
          evidence.package.extracted_player_sha256 = sha256File(join(PKG, "player"));
          const dataDir = join(PKG, "data");
          const player = join(PKG, "player");
          const parseChain = (stdout) => {
            const lines = stdout.split("\n");
            const results = [];
            for (const l of lines) {
              if (!l.startsWith("RESULT ")) continue;
              const fields = {};
              for (const part of l.slice("RESULT ".length).split(" ")) {
                const i = part.indexOf("=");
                if (i > 0) fields[part.slice(0, i)] = part.slice(i + 1);
              }
              results.push({ line: l, ...fields });
            }
            return {
              results,
              advances: lines.filter((l) => l.startsWith("CAMPAIGN_ADVANCE")).length,
              complete: lines.find((l) => l.startsWith("CAMPAIGN_COMPLETE")) ?? null,
            };
          };
          const chainOk = (exit, parsed) =>
            exit === 0 && parsed.results.length === levelIds.length &&
            parsed.results.every((r) => r.outcome === "win" && (intTicks(r) ?? 0) > 0 &&
              (() => { const p = scorePair(r.score); return Boolean(p && p[0] === p[1]); })()) &&
            parsed.advances === levelIds.length - 1 && parsed.complete !== null;
          const chainMatchesPlay = (parsed) =>
            parsed.results.length === levelIds.length &&
            parsed.results.every((r, i) =>
              `outcome=${r.outcome} score=${r.score} ticks=${r.ticks} player=${r.player}` ===
                evidence.levels[levelIds[i]].routes.play_scene.result);
          /* AC3 intact package FIRST: campaign chain as exported,
             before ANY external script/input is copied in. No
             declared victory at zero steps: every RESULT must be
             an observed win with ticks>0 (AC5). */
          const intact = run(player, ["--campaign", join(dataDir, "campana.json"),
            "--headless", "--new-game", "--save-dir", join(WORK, "save-intact")], { timeoutMs: 300_000 });
          const intactParsed = parseChain(intact.stdout);
          const intactPass = chainOk(intact.exit, intactParsed) && chainMatchesPlay(intactParsed);
          evidence.package.intact_chain = {
            status: intactPass ? "PASS" : "NOT_RUN",
            cause: intactPass ? null :
              `paquete intacto sin victoria observada en los ${levelIds.length} niveles (exit=${intact.exit} results=${intactParsed.results.length} advances=${intactParsed.advances} complete=${intactParsed.complete !== null}); la ruta paquete ejecutada es la copia con scripts de abajo, registrada aparte`,
            exit: intact.exit, ms: intact.ms,
            results: intactParsed.results.map((r) => normResult(r)),
            advances: intactParsed.advances, complete: intactParsed.complete,
            stderr_tail: intact.stderr.trim().slice(-300) || null,
          };
          console.log(`validar-590 package intact: ${evidence.package.intact_chain.status} results=${intactParsed.results.length}`);
          // Catalog ships in data/ (plan input); win scripts do not:
          // copy the committed scripts in and hash-verify them.
          // A mismatch means the copied route is never credited.
          cpSync(join(PROJECT, "scripts"), join(dataDir, "scripts"), { recursive: true });
          evidence.package.scripts_copied = readdirSync(join(dataDir, "scripts")).sort().map((f) => ({
            file: `data/scripts/${f}`, sha256: sha256File(join(dataDir, "scripts", f)),
            matches_repo: sha256File(join(dataDir, "scripts", f)) === sha256File(join(PROJECT, "scripts", f)),
          }));
          const scriptsHashOk = evidence.package.scripts_copied.every((s) => s.matches_repo);
          evidence.package.scripts_copied_status = scriptsHashOk ? "PASS" : "FAIL";
          if (!scriptsHashOk) {
            fail(null, "package-scripts-hash", `scripts copiados no coinciden con el repo: ${evidence.package.scripts_copied.filter((s) => !s.matches_repo).map((s) => s.file).join(",")}`);
          }
          const pkgPlayerSha = evidence.package.extracted_player_sha256;
          for (const id of levelIds) {
            const pkgScene = join(dataDir, "scenes", `${id}.scene.json`);
            const pkgScript = join(dataDir, "scripts", `${id}.win.txt`);
            const pkgRun = runRoute(id, "paquete", player,
              ["--headless", "--scene", pkgScene, "--script", pkgScript, "--trace"],
              { playerSha256: pkgPlayerSha, playerPath: player,
                source: { scene_sha256: sha256File(pkgScene), script_sha256: sha256File(pkgScript),
                  script_matches_repo: sha256File(pkgScript) === evidence.levels[id].script_sha256,
                  tar_sha256: evidence.package.tar_sha256 } });
            if (!pkgRun.rec.source.script_matches_repo) {
              pkgRun.rec.status = "FAIL";
              pkgRun.rec.status_reason = "script del paquete no coincide con el script del repo (hash)";
            }
            expectWin(id, "paquete", pkgRun.rec);
            const base = evidence.levels[id].routes.play_scene;
            if (pkgRun.rec.result !== base.result) {
              fail(id, "paquete_vs_play", `paquete=${pkgRun.rec.result} play_scene=${base.result}`);
            }
            // AC2: packaged trace hash must equal the play_scene trace.
            if (pkgRun.traces.length === 0) fail(id, "paquete_vs_play", "traza de paquete vacía");
            evidence.levels[id].paquete_vs_play_trace_sha_equal =
              pkgRun.rec.trace_sha256 === base.trace_sha256;
            if (!evidence.levels[id].paquete_vs_play_trace_sha_equal) {
              fail(id, "paquete_vs_play_trace", `trace_sha paquete=${pkgRun.rec.trace_sha256} play_scene=${base.trace_sha256}`);
            }
            evidence.levels[id].routes.paquete.jump_observed =
              pkgRun.rec.primary_evidence.apex_y !== null && pkgRun.rec.primary_evidence.apex_y > -160;
            if (!evidence.levels[id].routes.paquete.jump_observed) {
              fail(id, "paquete-jump", `sin salto observado en paquete (apex_y=${pkgRun.rec.primary_evidence.apex_y})`);
            }
          }
          /* in-engine campaign chain (transition, no external runner) */
          const saveDir = join(WORK, "save-chain");
          const chain = run(player, ["--campaign", join(dataDir, "campana.json"),
            "--headless", "--new-game", "--save-dir", saveDir], { timeoutMs: 300_000 });
          const parsed = parseChain(chain.stdout);
          const saveFile = join(saveDir, "lumi-gravedad", "progreso.json");
          const copiedPass = chainOk(chain.exit, parsed) && chainMatchesPlay(parsed);
          evidence.package.chain = {
            status: copiedPass ? "PASS" : "FAIL",
            exit: chain.exit, ms: chain.ms,
            results: parsed.results.map((r) => normResult(r)),
            advances: parsed.advances,
            complete: parsed.complete,
            matches_play_per_level: chainMatchesPlay(parsed),
            save_file: saveFile,
            save_sha256: existsSync(saveFile) ? sha256File(saveFile) : null,
            stderr_tail: chain.stderr.trim().slice(-300) || null,
          };
          if (!copiedPass) {
            fail(null, "package-chain", `exit=${chain.exit} results=${parsed.results.length} advances=${parsed.advances} complete=${parsed.complete} matches_play=${chainMatchesPlay(parsed)}`);
          }
          console.log(`validar-590 package: chain(${evidence.package.chain.status}) exit=${chain.exit} results=${parsed.results.length} advances=${parsed.advances}`);
        }
      }
    }
  }
}

/* ---------- AC2/AC3 probes (packaged player; dev fallback) ---------- */
{
  const usePkg = PKG && !has("--skip-package");
  const player = usePkg ? join(PKG, "player") : PLAY_WINDOW;
  const scene1 = usePkg ? join(PKG, "data/scenes/nivel-1.scene.json") : levelScene("nivel-1");
  const lockedScript = usePkg ? join(PKG, "data/scripts/probe-puerta-bloqueada.txt") : join(PROJECT, "scripts/probe-puerta-bloqueada.txt");
  const enemyRun = run(player, ["--headless", "--scene", scene1, "--inputs", Array(90).fill("R").join(",")]);
  const enemyResult = parseResult(enemyRun.stdout);
  evidence.probes.enemy_death = {
    via: usePkg ? "paquete" : "dev play-window (--skip-package)",
    exit: enemyRun.exit, result: normResult(enemyResult),
    expect: "exit=1 outcome=lose_enemy",
  };
  if (!(enemyRun.exit === 1 && enemyResult?.outcome === "lose_enemy")) {
    fail("nivel-1", "probe-enemigo", `exit=${enemyRun.exit} ${normResult(enemyResult)}`);
  }
  const doorRun = run(player, ["--headless", "--scene", scene1, "--script", lockedScript]);
  const doorResult = parseResult(doorRun.stdout);
  evidence.probes.locked_door = {
    via: usePkg ? "paquete" : "dev play-window (--skip-package)",
    exit: doorRun.exit, result: normResult(doorResult),
    expect: "exit=2 outcome=playing score=2/3 (goal reached without every seed)",
  };
  if (!(doorRun.exit === 2 && doorResult?.outcome === "playing" && doorResult?.score === "2/3")) {
    fail("nivel-1", "probe-puerta", `exit=${doorRun.exit} ${normResult(doorResult)}`);
  }
  const restartRun = run(player, ["--headless", "--scene", scene1, "--trace",
    "--inputs", [...Array(8).fill("R"), "RESTART", "R", "R"].join(",")]);
  const restartResult = parseResult(restartRun.stdout);
  const restartLines = restartRun.stdout.split("\n");
  const restartIdx = restartLines.findIndex((l) => l.startsWith("restart"));
  const restartSeen = restartIdx >= 0;
  // AC2: restart is credited only if the trace after the restart
  // line shows position restored near spawn AND score marker reset.
  const postTick = restartSeen
    ? restartLines.slice(restartIdx + 1).find((l) => l.startsWith("tick=")) ?? null
    : null;
  const postX = postTick ? tracePlayerX(postTick) : null;
  const postScore = postTick ? traceScore(postTick) : null;
  const restartPositionOk = postX !== null && postX <= -300;
  const restartMarkerOk = postScore !== null && postScore[0] === 0;
  evidence.probes.restart = {
    via: usePkg ? "paquete" : "dev play-window (--skip-package)",
    exit: restartRun.exit, result: normResult(restartResult), restart_line_seen: restartSeen,
    ticks: intTicks(restartResult),
    post_restart_tick: postTick,
    post_restart_player_x: postX,
    post_restart_score: postScore ? `${postScore[0]}/${postScore[1]}` : null,
    position_restored: restartPositionOk,
    marker_reset: restartMarkerOk,
    expect: "exit=2 outcome=playing ticks>0 + restart trace line + post-restart tick player x<=-300 and score 0/N",
  };
  if (!(restartRun.exit === 2 && restartResult?.outcome === "playing" && restartSeen &&
        (intTicks(restartResult) ?? 0) > 0 && restartPositionOk && restartMarkerOk)) {
    fail("nivel-1", "probe-reinicio", `exit=${restartRun.exit} seen=${restartSeen} x=${postX} score=${evidence.probes.restart.post_restart_score} ${normResult(restartResult)}`);
  }
  evidence.probes.enemy_death.ticks = intTicks(enemyResult);
  if (!((intTicks(enemyResult) ?? 0) > 0)) {
    fail("nivel-1", "probe-enemigo", `sin ticks ejecutados: ${normResult(enemyResult)}`);
  }
  evidence.probes.locked_door.ticks = intTicks(doorResult);
  if (!((intTicks(doorResult) ?? 0) > 0)) {
    fail("nivel-1", "probe-puerta", `sin ticks ejecutados: ${normResult(doorResult)}`);
  }
  const jumpRoutes = ["play_scene", "replay", ...(evidence.levels["nivel-1"].routes.paquete ? ["paquete"] : [])];
  evidence.probes.jump = {
    nivel_1_apex_y: evidence.levels["nivel-1"].jump_apex_y,
    observed_by_route: Object.fromEntries(jumpRoutes.map((r) => [r, evidence.levels["nivel-1"].routes[r]?.jump_observed ?? null])),
    observed: evidence.levels["nivel-1"].jump_observed,
    expect: "apex origin > -160 in every executed route trace (spawn lane -244; gravity jump rises ~151)",
  };
  if (!evidence.levels["nivel-1"].jump_observed) fail("nivel-1", "probe-salto", "no jump apex observed in play_scene trace");
  console.log(`validar-590 probes: enemy=${evidence.probes.enemy_death.result} door=${evidence.probes.locked_door.result} restart_seen=${restartSeen} post_x=${postX}`);
}

/* ---------- AC2: every control exercised or claim limited ---------- */
{
  const scene1 = levelScene("nivel-1");
  const probe = (name, inputs) => {
    const r = run(PLAY_SCENE, ["--scene", scene1, "--inputs", inputs, "--trace"]);
    const result = parseResult(r.stdout);
    const traces = traceLines(r.stdout);
    const ticksList = traces.filter((l) => l.startsWith("tick="));
    for (const t of scriptTokens(inputs)) observedControls.add(t);
    return { name, inputs, exit: r.exit, result: normResult(result), ticks: intTicks(result),
      trace_tick_lines: ticksList.length, last_tick: ticksList.at(-1) ?? null, traces };
  };
  const pL = probe("L", "L,L,L");
  const pLJ = probe("LJ", "R,R,R,R,R,R,R,R,LJ,L,L,L");
  const pNone = probe(".", ".,.");
  observedControls.add("RESTART");
  // Expectations are relative to observed tick-1 positions, never
  // to assumed spawn constants: L moves left of the NONE lane,
  // LJ rises above it within a few ticks, NONE does not move.
  const firstX = tracePlayerX(pNone.traces.find((l) => l.startsWith("tick=")) ?? "");
  const lOk = pL.exit === 2 && (pL.ticks ?? 0) > 0 && pL.trace_tick_lines === 3 &&
    firstX !== null && tracePlayerX(pL.last_tick ?? "") !== null &&
    tracePlayerX(pL.last_tick) < firstX;
  const ljApex = pLJ.traces.reduce((m, l) => {
    const y = tracePlayerY(l);
    return y === null ? m : Math.max(m, y);
  }, -Infinity);
  const ljTicks = pLJ.traces.filter((l) => l.startsWith("tick="));
  const ljOk = pLJ.exit === 2 && (pLJ.ticks ?? 0) > 0 && ljTicks.length === 12 &&
    tracePlayerX(ljTicks[7] ?? "") !== null && tracePlayerX(pLJ.last_tick ?? "") !== null &&
    tracePlayerX(pLJ.last_tick) < tracePlayerX(ljTicks[7]) &&
    Number.isFinite(ljApex) && ljApex > -244;
  const noneTicks = pNone.traces.filter((l) => l.startsWith("tick="));
  const noneOk = pNone.exit === 2 && pNone.ticks === 2 && noneTicks.length === 2 &&
    noneTicks.every((l) => tracePlayerX(l) === firstX) &&
    noneTicks.every((l) => tracePlayerY(l) === tracePlayerY(noneTicks[0]));
  const strip = ({ traces, ...rest }) => rest;
  evidence.controls = {
    exercised: CANONICAL_CONTROLS.filter((c) => observedControls.has(c)),
    not_exercised: CANONICAL_CONTROLS.filter((c) => !observedControls.has(c)),
    claim: "solo se acreditan los controles ejercitados en esta corrida (ver exercised); los scripts de victoria aportan R/J/RJ/. y los probes aportan L/LJ/./RESTART",
    probes: { L: strip(pL), LJ: strip(pLJ), none: strip(pNone) },
    status: lOk && ljOk && noneOk &&
      CANONICAL_CONTROLS.every((c) => observedControls.has(c)) ? "PASS" : "FAIL",
  };
  if (evidence.controls.status === "FAIL") {
    fail("nivel-1", "controls", `L=${lOk} LJ=${ljOk} none=${noneOk} exercised=${evidence.controls.exercised.join(",")}`);
  }
  console.log(`validar-590 controls: ${evidence.controls.status} exercised=${evidence.controls.exercised.join(",")}`);
}

/* ---------- window probe (native route) ---------- */
{
  // AC1: a timeout never accredits interaction. Timeout-alive
  // records liveness (process alive, scene line printed) as
  // partial evidence only; the window-interaction surface stays
  // NOT_RUN and counts separately — never PASS, never hidden.
  const hasDisplay = Boolean(process.env.DISPLAY || process.env.WAYLAND_DISPLAY);
  if (!hasDisplay) {
    evidence.window = { status: "NOT_RUN", verdict: "NOT_RUN", alive_only: false, cause: "sin DISPLAY ni WAYLAND_DISPLAY en este host; interacción de ventana no ejercitada" };
  } else if (PKG && SLUG && !has("--skip-package")) {
    const launch = run("timeout", [String(WINDOW_SECONDS), join(PKG, SLUG)], { timeoutMs: (WINDOW_SECONDS + 10) * 1000 });
    const camp = run("timeout", [String(WINDOW_SECONDS), join(PKG, "player"),
      "--campaign", join(PKG, "data/campana.json"), "--from", "nivel-5",
      "--save-dir", join(WORK, "save-window")], { timeoutMs: (WINDOW_SECONDS + 10) * 1000 });
    const alive = (r) => r.exit === 124;
    const bothAlive = alive(launch) && alive(camp);
    evidence.window = {
      launcher: { exit: launch.exit, alive: alive(launch), first_line: launch.stdout.split("\n")[0] ?? null },
      campaign_from_nivel_5: { exit: camp.exit, alive: alive(camp), first_line: camp.stdout.split("\n")[0] ?? null },
      status: bothAlive ? "NOT_RUN" : "FAIL",
      verdict: bothAlive ? "NOT_RUN" : "FAIL",
      alive_only: bothAlive,
      cause: bothAlive
        ? "timeout-alive acredita solo proceso vivo con escena cargada; un timeout nunca acredita interacción (AC1): superficie de interacción NOT_RUN"
        : null,
    };
    if (!bothAlive) {
      fail(null, "ventana", `launcher exit=${launch.exit} campaign exit=${camp.exit} out=${(launch.stdout + camp.stdout).slice(0, 300)}`);
    }
  } else {
    evidence.window = { status: "NOT_RUN", verdict: "NOT_RUN", alive_only: false, cause: "--skip-package o sin paquete extraido; ventana no ejercitada" };
  }
  console.log(`validar-590 window: ${evidence.window.verdict} alive_only=${evidence.window.alive_only}`);
}

/* ---------- preview Play chain (prebuilt test binary if present) ---------- */
{
  const deps = join(repoRoot, "target/debug/deps");
  let best = null;
  if (existsSync(deps)) {
    for (const f of readdirSync(deps)) {
      if (!f.startsWith("shared_gameplay_preview-") || f.endsWith(".d") || f.includes(".")) continue;
      const p = join(deps, f);
      try {
        const st = statSync(p);
        if (st.isFile() && (st.mode & 0o111) && (!best || st.mtimeMs > best.mtimeMs)) best = { p, mtimeMs: st.mtimeMs };
      } catch { /* raced unlink */ }
    }
  }
  if (!best) {
    evidence.preview_chain_test = { status: "NOT_RUN", verdict: "NOT_RUN", cause: "sin binario shared_gameplay_preview precompilado en target/debug/deps" };
  } else {
    const t = run(best.p, [], { timeoutMs: 300_000 });
    const tail = t.stdout.trim().split("\n").slice(-3).join(" | ");
    // AC5: exit 0 alone is a declaration; credit requires tests
    // actually passed (>=1). This simulated/preview adapter never
    // accredits window interaction (AC1) — its own surface only.
    const m = `${t.stdout}\n${t.stderr}`.match(/(\d+) passed/);
    const passedCount = m ? Number(m[1]) : 0;
    const ok = t.exit === 0 && passedCount >= 1;
    evidence.preview_chain_test = {
      binary: best.p, binary_sha256: sha256File(best.p),
      exit: t.exit, ms: t.ms, tail, passed_count: passedCount,
      status: ok ? "PASS" : "FAIL", verdict: ok ? "PASS" : "FAIL",
    };
    if (!ok) fail(null, "preview-chain", `exit=${t.exit} passed=${passedCount} tail=${tail}`);
  }
  console.log(`validar-590 preview-chain: ${evidence.preview_chain_test.verdict}`);
}

/* ---------- verdict + evidence ---------- */
evidence.duration_ms = Date.now() - startedMs;
// Routes never attempted are NOT_RUN records, never absent keys
// that could be miscounted as passes (AC1).
for (const id of levelIds) {
  for (const routeName of ["play_scene", "replay", "paquete"]) {
    if (!evidence.levels[id].routes[routeName]) {
      notRunRoute(id, routeName,
        routeName === "paquete"
          ? (has("--skip-package") ? "--skip-package: ruta de paquete no ejercitada" : "paquete no extraído: ruta no ejercitada")
          : "ruta no ejercitada");
    }
  }
}
const jumpsOk = levelIds.every((id) => evidence.levels[id].jump_observed);
if (!evidence.first_failure && !jumpsOk) fail(null, "jump", "algun nivel sin salto observado");
// Summary counts distinguish PASS / FAIL / NOT_RUN per route
// cell (level x route) and per surface; NOT_RUN is never PASS.
const routeCounts = { PASS: 0, FAIL: 0, NOT_RUN: 0 };
const byRoute = {};
for (const routeName of ["play_scene", "replay", "paquete"]) {
  byRoute[routeName] = { PASS: 0, FAIL: 0, NOT_RUN: 0 };
  for (const id of levelIds) {
    const s = evidence.levels[id].routes[routeName].status;
    routeCounts[s] += 1;
    byRoute[routeName][s] += 1;
  }
}
const rollup = (statuses) =>
  statuses.includes("FAIL") ? "FAIL" : statuses.includes("NOT_RUN") ? "NOT_RUN" : "PASS";
const surfaces = {
  play_scene: rollup(levelIds.map((id) => evidence.levels[id].routes.play_scene.status)),
  replay: rollup(levelIds.map((id) => evidence.levels[id].routes.replay.status)),
  paquete: rollup(levelIds.map((id) => evidence.levels[id].routes.paquete.status)),
  probes: (() => {
    const p = evidence.probes;
    const ok = p.enemy_death?.exit === 1 && p.enemy_death?.result?.includes("outcome=lose_enemy") && (p.enemy_death?.ticks ?? 0) > 0 &&
      p.locked_door?.exit === 2 && p.locked_door?.result?.includes("outcome=playing") && p.locked_door?.result?.includes("score=2/3") && (p.locked_door?.ticks ?? 0) > 0 &&
      p.restart?.position_restored === true && p.restart?.marker_reset === true &&
      p.jump?.observed === true;
    return ok ? "PASS" : "FAIL";
  })(),
  mutation: evidence.mutation_check?.status ?? "NOT_RUN",
  collider_mutation: evidence.collider_mutation_check?.status ?? "NOT_RUN",
  controls: evidence.controls?.status ?? "NOT_RUN",
  package_intact: evidence.package?.intact_chain?.status ?? "NOT_RUN",
  package_chain_copied_scripts: evidence.package?.chain?.status ?? "NOT_RUN",
  package_scripts_hash: evidence.package?.scripts_copied_status ?? "NOT_RUN",
  window_interaction: evidence.window?.status ?? "NOT_RUN",
  preview_chain: evidence.preview_chain_test?.status ?? "NOT_RUN",
};
if (evidence.first_failure) {
  // Any recorded failure attributed to a surface marks it FAIL
  // in the published rollup (probes/mutation already covered).
  for (const s of Object.keys(surfaces)) {
    if (evidence.first_failure.route === s) surfaces[s] = "FAIL";
  }
  if (evidence.first_failure.route === "package-chain") surfaces.package_chain_copied_scripts = "FAIL";
  if (evidence.first_failure.route === "package-scripts-hash") surfaces.package_scripts_hash = "FAIL";
  if (evidence.first_failure.route === "ventana") surfaces.window_interaction = "FAIL";
  if (evidence.first_failure.route === "preview-chain") surfaces.preview_chain = "FAIL";
  if (evidence.first_failure.route === "collider-mutation") surfaces.collider_mutation = "FAIL";
  if (evidence.first_failure.route === "mutation") surfaces.mutation = "FAIL";
  if (evidence.first_failure.route === "controls") surfaces.controls = "FAIL";
}
const notRunSurfaces = Object.entries(surfaces).filter(([, v]) => v === "NOT_RUN").map(([k]) => k);
const failSurfaces = Object.entries(surfaces).filter(([, v]) => v === "FAIL").map(([k]) => k);
evidence.summary = {
  route_cells: routeCounts, by_route: byRoute,
  surfaces, not_run_surfaces: notRunSurfaces, fail_surfaces: failSurfaces,
  victory_observed_cells: levelIds.reduce((n, id) =>
    n + ["play_scene", "replay", "paquete"].filter((r) => evidence.levels[id].routes[r].victory_observed).length, 0),
};
// Aggregate: PASS only when every surface executed PASS; a
// missing mandatory surface is PARTIAL, never silent PASS (R17).
evidence.verdict = evidence.first_failure || failSurfaces.length > 0 ? "FAIL"
  : notRunSurfaces.length > 0 ? "PARTIAL" : "PASS";
evidence.first_failure ??= null;
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(evidence, null, 2) + "\n");
console.log(`\nvalidar-590 TABLA por nivel/ruta (estado; ticks declarados; SHA Player recortado)`);
for (const id of levelIds) {
  const L = evidence.levels[id];
  const cell = (r) => r.player_sha256
    ? `${r.status} player=${short(r.player_sha256)} t=${r.primary_evidence?.declared_ticks ?? "—"}`
    : `${r.status}`;
  console.log(`${id} scene=${short(L.scene_sha256)} play_scene=[${cell(L.routes.play_scene)}] replay=[${cell(L.routes.replay)}] paquete=[${cell(L.routes.paquete)}] apex=${L.jump_apex_y} snap=${short(L.load_snapshot.sha256)}`);
}
console.log(`validar-590 COUNTS ${JSON.stringify(routeCounts)} surfaces=${JSON.stringify(surfaces)} not_run_surfaces=${notRunSurfaces.join(",") || "none"}`);
console.log(`validar-590 verdict=${evidence.verdict} duration_ms=${evidence.duration_ms} evidence=${OUT}`);
if (evidence.first_failure) console.log(`validar-590 FIRST_FAILURE ${JSON.stringify(evidence.first_failure)}`);
process.exit(evidence.verdict === "PASS" ? 0 : 1);
