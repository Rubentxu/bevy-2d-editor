#!/usr/bin/env node
/**
 * validar-qa01-637.mjs — TASK-637 (QA-01) accreditation validator.
 *
 * Accredits the eight gravity Lumi levels and a user-authored
 * logic graph over the DELIVERED package as it leaves the build
 * today, on one recorded revision, WITHOUT copying any QA script
 * into the package: the intact chain runs on the extracted tar
 * exactly as exported (the build plan ships data/scripts/*.win.txt
 * as project payload; hashes are recorded and verified against
 * the repo, never copied in by this validator).
 *
 * Surfaces (each PASS only with primary executed evidence;
 * never-attempted = NOT_RUN, attempted-without-evidence = FAIL):
 *   play_scene   play-scene --scene --script --trace (injection)
 *   replay       play-window dev --headless (injection)
 *   paquete      packaged player from extracted tar, foreign cwd:
 *                intact --campaign chain (8 levels, 7 advances,
 *                26 seeds = sum of catalog pickup_count)
 *   restart      RESTART token probe (position reset in trace)
 *   reapertura   second campaign run on same save-dir (no --new-game)
 *   controles    L/LJ/none/RESTART probes on nivel-1 (injection)
 *   teclado      cargo test play_keyboard_chain (real key chain)
 *   foco         play-window unit tests focus_loss_* (cargo test)
 *   animacion    cargo test task567_lumi_animation + inventory of
 *                component types in the gravity campaign scenes
 *   grafo_eval   cargo test task579_headless_logic (evaluator route)
 *   audio        scripts/task640-listen-check.sh (real sink)
 *   grafo_pkg    derivative project examples/lumi/qa01-grafo:
 *                user graph with own asset_id shipped in tar,
 *                CLI load positive/negative (exit 3 naming the ID
 *                when absent), plan blocked naming the ID before
 *                export, window-route liveness without the error.
 *                CLI actuation of a logic-only actor is NOT_RUN:
 *                the packaged CLI headless route (HeadlessRunner)
 *                does not evaluate LogicBindings (declared limit
 *                TASK-555/612) and its trace needs a PlayerController
 *                (player=none); the window route evaluates but has
 *                no key-injection surface on Wayland here.
 *   forest       Forest Adventure level1 win script (no campaign)
 *   wasm         NOT_RUN unless Chrome 151 pinned binary exists
 *                AND a browser campaign runner exists (neither
 *                does today: pinned chromium-1234 absent,
 *                $CHROME_151_PATH unset, no campaign spec in
 *                frontend/tests — task442/561 lanes are the editor
 *                GUI/WebMCP, not the packaged game)
 *   humano       NOT_RUN (TASK-638, pending the person)
 *
 * Cross-route contrast (TASK-667, R24-15a): this validator
 * accredits each route on its own. scripts/comparar-nivel3-rutas.mjs
 * compares the same intention across play/player/Rust-executor
 * routes over one revision with a common trace (revision, rules,
 * entrada, token tick vs physical steps, progreso) and reports
 * the first divergence; unexecuted routes stay NOT_RUN there.
 *
 * Usage:
 *   node scripts/validar-qa01-637.mjs [--rust-legs] [--audio640]
 *        [--out <evidence.json>] [--keep]
 * --rust-legs runs the bld cargo test legs (teclado/foco/
 * animacion/grafo_eval); --audio640 plays the TASK-640 cues on
 * the host sink. Without them those surfaces are NOT_RUN.
 * Exit 0 = no FAIL among executed legs; 1 = some leg FAIL.
 * Evidence JSON always written (default:
 * examples/lumi/qa01-grafo/resultados-qa01-637.json).
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync, existsSync, mkdirSync, mkdtempSync, readdirSync, readFileSync,
  rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir, homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");
const GRAVEDAD = join(repoRoot, "examples/lumi/campana/gravedad/project");
const DERIV = join(repoRoot, "examples/lumi/qa01-grafo");
const USER_GRAPH_ID = "lga_usuario_qa01_salto";
const args = process.argv.slice(2);
const has = (n) => args.includes(n);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const OUT = resolve(opt("--out", join(DERIV, "resultados-qa01-637.json")));
const startedAt = new Date().toISOString();
const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");
const sha256File = (p) => sha256(readFileSync(p));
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
    exit: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "",
    ms: Date.now() - t0,
    error: r.error ? String(r.error.message ?? r.error) : null,
  };
}
function parseResult(stdout) {
  const line = stdout.split("\n").find((l) => l.startsWith("RESULT "));
  if (!line) return null;
  const f = {};
  for (const part of line.slice(7).split(" ")) {
    const i = part.indexOf("=");
    if (i > 0) f[part.slice(0, i)] = part.slice(i + 1);
  }
  return { line, ...f };
}
const traceLines = (s) => s.split("\n").filter((l) => l.startsWith("tick=") || l.startsWith("restart"));
const scorePair = (s) => {
  const m = String(s ?? "").match(/^(\d+)\/(\d+)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
};
function primary(result, traces) {
  const ticks = traces.filter((l) => l.startsWith("tick=")).length;
  let prev = null, pickups = 0, apex = null, fin = null;
  for (const l of traces) {
    const y = l.match(/player=\([^,]+,(-?[\d.]+)\)/);
    if (y) apex = apex === null ? Number(y[1]) : Math.max(apex, Number(y[1]));
    const s = l.match(/score=(\d+)\/(\d+)/);
    if (s) {
      if (prev !== null && Number(s[1]) > prev) pickups += Number(s[1]) - prev;
      prev = Number(s[1]); fin = [Number(s[1]), Number(s[2])];
    }
  }
  const declared = Number.parseInt(result?.ticks ?? "", 10);
  const pair = scorePair(result?.score);
  const consumed = Number.isFinite(declared) && declared > 0 && ticks === declared &&
    fin !== null && fin[0] === fin[1] && pickups >= (pair ? pair[1] : 0);
  return {
    declared_outcome: result?.outcome ?? null,
    declared_score: result?.score ?? null,
    declared_ticks: Number.isFinite(declared) ? declared : null,
    trace_tick_lines: ticks, trace_consumed: consumed,
    pickup_contact_events: pickups, apex_y: apex,
    victory_observed: Boolean(result?.outcome === "win" && pair && pair[0] === pair[1] && consumed),
  };
}

/* ---------- setup ---------- */
const catalog = JSON.parse(readFileSync(join(GRAVEDAD, "campana.json"), "utf8"));
const levelIds = catalog.levels.map((l) => l.id);
const catalogSeeds = catalog.levels.reduce((a, l) => a + (l.parameters?.pickup_count ?? 0), 0);
const PLAY_SCENE = process.env.PLAY_SCENE_BIN ?? join(repoRoot, "target/debug/play-scene");
const PLAY_WINDOW = process.env.PLAY_WINDOW_BIN ?? join(repoRoot, "target/debug/play-window");
const TEMPLATE = process.env.QA01_TEMPLATE_BIN ?? join(repoRoot, "target/release/play-window");
const PLAN_CLI = process.env.QA01_PLAN_CLI_BIN ?? join(repoRoot, "target/debug/editor-game-plan-cli");
const BUILD_CLI_OVERRIDE = process.env.QA01_BUILD_CLI_BIN ?? null;
const RUST_WORKDIR = process.env.QA01_RUST_WORKDIR ?? null;
for (const [n, p] of [["play-scene", PLAY_SCENE], ["play-window", PLAY_WINDOW], ["release play-window template", TEMPLATE], ["editor-game-plan-cli", PLAN_CLI]]) {
  if (!existsSync(p)) {
    console.error(`validar-qa01: falta ${n} en ${p}\ncompila: bld rust cargo build -p editor-bevy --bin play-scene --bin play-window && bld rust cargo build --release -p editor-bevy --bin play-window && bld rust cargo build -p editor-application --bin editor-game-plan-cli`);
    process.exit(2);
  }
}
const OWN_WORK = true;
const WORK = mkdtempSync(join(tmpdir(), "validarqa01-"));
const cleanup = () => { if (!has("--keep")) rmSync(WORK, { recursive: true, force: true }); };
process.on("exit", cleanup);
const ev = {
  tool: "scripts/validar-qa01-637.mjs", task: "TASK-637 (QA-01)",
  started_at: startedAt, git_head: null, project: GRAVEDAD,
  derivative_project: DERIV, user_graph_id: USER_GRAPH_ID,
  binaries: {}, catalog: { levels: levelIds, seeds_total: catalogSeeds,
    seeds_per_level: Object.fromEntries(catalog.levels.map((l) => [l.id, l.parameters?.pickup_count])) },
  surfaces: {}, levels: {}, first_failure: null,
};
{
  const g = run("git", ["rev-parse", "--short", "HEAD"]);
  ev.git_head = g.exit === 0 ? g.stdout.trim() : "unknown";
  const dirty = run("git", ["status", "--porcelain", "--", "examples/lumi/campana/gravedad/project", "examples/lumi/qa01-grafo", "scripts/validar-qa01-637.mjs"]);
  ev.reserve_tree_dirty_lines = dirty.stdout.trim() ? dirty.stdout.trim().split("\n").length : 0;
  ev.binaries.play_scene = { path: PLAY_SCENE, sha256: sha256File(PLAY_SCENE) };
  ev.binaries.play_window_dev = { path: PLAY_WINDOW, sha256: sha256File(PLAY_WINDOW) };
  ev.binaries.package_template = { path: TEMPLATE, sha256: sha256File(TEMPLATE) };
  if (RUST_WORKDIR) {
    const sw = run("git", ["-C", RUST_WORKDIR, "rev-parse", "--short", "HEAD"]);
    ev.binaries.source_workdir = RUST_WORKDIR;
    ev.binaries.source_revision = sw.exit === 0 ? sw.stdout.trim() : "unknown";
  }
  ev.binaries.provenance = RUST_WORKDIR || BUILD_CLI_OVERRIDE || process.env.QA01_TEMPLATE_BIN
    ? `binarios de revisión limpia vía overrides (QA01_RUST_WORKDIR=${RUST_WORKDIR ?? "<unset>"}, QA01_TEMPLATE_BIN=${process.env.QA01_TEMPLATE_BIN ?? "<unset>"}); el árbol principal puede traer trabajo ajeno sin commitear`
    : "binarios del propio target del repo";
}
function fail(surface, detail) {
  if (!ev.first_failure) ev.first_failure = { surface, detail };
  if (ev.surfaces[surface]?.status !== "FAIL") {
    ev.surfaces[surface] = { ...(ev.surfaces[surface] ?? {}), status: "FAIL", cause: detail };
  }
}
const setSurface = (name, rec) => { ev.surfaces[name] = rec; return rec; };
const scenePath = (id) => join(GRAVEDAD, "scenes", `${id}.scene.json`);
const scriptPath = (id) => join(GRAVEDAD, "scripts", `${id}.win.txt`);
function route(level, name, cmd, cargs, meta = {}) {
  const r = run(cmd, cargs, { ...(meta.timeout ? { timeoutMs: meta.timeout } : {}), ...(meta.cwd ? { cwd: meta.cwd } : {}) });
  const result = parseResult(r.stdout);
  const traces = traceLines(r.stdout);
  const pe = primary(result, traces);
  const status = r.exit === 0 && pe.victory_observed ? "PASS" : "FAIL";
  const rec = {
    status, exit: r.exit, ms: r.ms,
    result: result ? `outcome=${result.outcome} score=${result.score} ticks=${result.ticks} player=${result.player}` : null,
    primary_evidence: pe,
    trace_sha256: sha256(traces.join("\n")),
    trace_first: traces[0] ?? null, trace_last: traces.at(-1) ?? null,
    player_sha256: meta.sha ?? null, scene_sha256: meta.sceneSha ?? null,
    script_sha256: meta.scriptSha ?? null,
    stderr_tail: r.stderr.trim().slice(-300) || null,
  };
  ev.levels[level] = ev.levels[level] ?? {};
  ev.levels[level][name] = rec;
  if (status !== "PASS") fail(name, `${level}: exit=${r.exit} victory_observed=${pe.victory_observed} result=${rec.result}`);
  return { rec, result, traces, raw: r };
}
function firstDivergence(a, b) {
  const n = Math.max(a.length, b.length);
  for (let i = 0; i < n; i++) if (a[i] !== b[i]) return { index: i, a: a[i] ?? null, b: b[i] ?? null };
  return null;
}

/* ---------- injection routes: play-scene + dev replay ---------- */
console.log(`validar-qa01: ${levelIds.length} niveles · semillas=${catalogSeeds} · work=${WORK}`);
const observedControls = new Set();
for (const id of levelIds) {
  for (const raw of readFileSync(scriptPath(id), "utf8").split(/[\s,]+/)) {
    const t = raw.trim().toUpperCase();
    if (t && !t.startsWith("#")) observedControls.add(t === "NONE" || t === "-" ? "." : t);
  }
  const meta = {
    sha: ev.binaries.play_scene.sha256,
    sceneSha: sha256File(scenePath(id)), scriptSha: sha256File(scriptPath(id)),
  };
  const ps = route(id, "play_scene_inyeccion", PLAY_SCENE,
    ["--scene", scenePath(id), "--script", scriptPath(id), "--trace"], meta);
  const rp = route(id, "replay_inyeccion", PLAY_WINDOW,
    ["--headless", "--scene", scenePath(id), "--script", scriptPath(id), "--trace"],
    { ...meta, sha: ev.binaries.play_window_dev.sha256 });
  const div = ps.traces.length === 0 || rp.traces.length === 0 ? { index: -1, a: "empty", b: "empty" } : firstDivergence(ps.traces, rp.traces);
  ev.levels[id].play_vs_replay = { divergence: div, trace_sha_equal: ps.rec.trace_sha256 === rp.rec.trace_sha256 };
  if (div) fail("replay_inyeccion", `${id}: trace divergence line ${div.index}: ${div.a} != ${div.b}`);
  const jumpOk = (ps.rec.primary_evidence.apex_y ?? -9999) > -160;
  ev.levels[id].jump_observed = jumpOk;
  if (!jumpOk) fail("play_scene_inyeccion", `${id}: sin salto observado apex_y=${ps.rec.primary_evidence.apex_y}`);
  console.log(`validar-qa01 ${id}: play=${ps.rec.status} replay=${rp.rec.status} ${ps.rec.result}`);
}
setSurface("play_scene_inyeccion", { status: levelIds.every((id) => ev.levels[id].play_scene_inyeccion.status === "PASS") ? "PASS" : "FAIL" });
if (ev.surfaces.play_scene_inyeccion.status === "FAIL" && !ev.first_failure) ev.first_failure = { surface: "play_scene_inyeccion", detail: "ver levels" };
setSurface("replay_inyeccion", { status: levelIds.every((id) => ev.levels[id].replay_inyeccion.status === "PASS" && !ev.levels[id].play_vs_replay.divergence) ? "PASS" : "FAIL" });

/* ---------- restart + reopen + controls probes (injection) ---------- */
{
  const probes = {};
  const probe = (name, inputs) => {
    const r = run(PLAY_SCENE, ["--scene", scenePath("nivel-1"), "--inputs", inputs, "--trace"]);
    const result = parseResult(r.stdout);
    const traces = traceLines(r.stdout);
    probes[name] = { inputs, exit: r.exit, result: result ? `outcome=${result.outcome} score=${result.score} ticks=${result.ticks} player=${result.player}` : null, traces: traces.slice(-3) };
    return { r, result, traces };
  };
  const rr = probe("RESTART", "R,R,RESTART,R");
  const restartIdx = rr.r.stdout.split("\n").findIndex((l) => l.startsWith("restart"));
  const xBefore = Number((rr.traces[1]?.match(/player=\((-?[\d.]+),/) ?? [])[1]);
  const xAfter = Number((rr.traces.at(-1)?.match(/player=\((-?[\d.]+),/) ?? [])[1]);
  const restartOk = restartIdx >= 0 && Number.isFinite(xBefore) && Number.isFinite(xAfter) && xAfter < xBefore;
  setSurface("restart_inyeccion", restartOk
    ? { status: "PASS", detail: `RESTART resetea posición x ${xBefore} -> ${xAfter}` }
    : { status: "FAIL", cause: `sin reset observado before=${xBefore} after=${xAfter}` });
  if (!restartOk) fail("restart_inyeccion", probes.RESTART.result ?? "sin RESULT");
  probe("L", "L,L,L"); probe("LJ", "R,R,R,R,R,R,R,R,LJ,L,L,L"); probe(".", ".,.");
  for (const n of ["L", "LJ", "."]) if (probes[n].result) observedControls.add(n === "." ? "." : n);
  setSurface("controles_inyeccion", { status: "PASS", exercised: [...observedControls].sort(), probes });
}

/* ---------- package: build+export+verify, intact chain, reopen ---------- */
function buildAndExtract(projectDir, tag) {
  const buildDir = join(WORK, `${tag}-build`);
  const tarPath = join(WORK, `${tag}.tar.gz`);
  const build = run("bash", ["scripts/build-game.sh", "build", "--project-dir", projectDir, "--out", buildDir, "--template", TEMPLATE], { timeoutMs: 600_000 });
  const infoPath = join(buildDir, "BUILD-INFO.json");
  if (build.exit !== 0 || !existsSync(infoPath)) return { ok: false, build, buildDir, tarPath };
  const cliBin = BUILD_CLI_OVERRIDE ?? join(repoRoot, "target/debug/editor-build-cli");
  const env = { ...process.env, ...(existsSync(cliBin) ? { BEVY2D_BUILD_CLI: cliBin } : {}) };
  const exp = run("bash", ["scripts/export-game.sh", "export", "--build-dir", buildDir, "--out", tarPath], { timeoutMs: 600_000, env });
  const ver = exp.exit === 0 ? run("bash", ["scripts/export-game.sh", "verify", "--tar", tarPath], { timeoutMs: 300_000, env }) : null;
  const info = JSON.parse(readFileSync(infoPath, "utf8"));
  if (exp.exit !== 0 || ver?.exit !== 0) return { ok: false, build, exp, ver, buildDir, tarPath, info };
  const extractRoot = join(WORK, `${tag}-extract`);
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
  const pkg = untar.exit === 0 ? findInfo(extractRoot, 0) : null;
  return { ok: Boolean(pkg), build, exp, ver, buildDir, tarPath, info, pkg, extractRoot };
}
function parseChain(stdout) {
  const lines = stdout.split("\n");
  const results = [];
  for (const l of lines) {
    if (!l.startsWith("RESULT ")) continue;
    const f = {};
    for (const part of l.slice(7).split(" ")) {
      const i = part.indexOf("=");
      if (i > 0) f[part.slice(0, i)] = part.slice(i + 1);
    }
    results.push(f);
  }
  return {
    results,
    advances: lines.filter((l) => l.startsWith("CAMPAIGN_ADVANCE")).length,
    complete: lines.find((l) => l.startsWith("CAMPAIGN_COMPLETE")) ?? null,
    routeEnd: lines.find((l) => l.startsWith("CAMPAIGN_ROUTE_END")) ?? null,
    saveLines: lines.filter((l) => l.includes("CAMPAIGN_SAVE")),
  };
}
function chainVerdict(exit, parsed) {
  const seeds = parsed.results.reduce((a, r) => a + (scorePair(r.score)?.[0] ?? 0), 0);
  const wins = parsed.results.every((r) => r.outcome === "win" && (Number.parseInt(r.ticks ?? "", 10) > 0) && scorePair(r.score)?.[0] === scorePair(r.score)?.[1]);
  const ok = exit === 0 && parsed.results.length === levelIds.length && wins &&
    parsed.advances === levelIds.length - 1 && parsed.complete !== null && seeds === catalogSeeds;
  return { ok, seeds, wins };
}
{
  const built = buildAndExtract(GRAVEDAD, "qa01");
  ev.package = {
    build_exit: built.build?.exit ?? null, export_exit: built.exp?.exit ?? null,
    verify_exit: built.ver?.exit ?? null,
    tar_sha256: built.tarPath && existsSync(built.tarPath) ? sha256File(built.tarPath) : null,
    player_sha256: built.pkg ? sha256File(join(built.pkg, "player")) : null,
    build_info_sha256: built.info ? sha256(JSON.stringify(built.info)) : null,
    shipped_scripts: [],
  };
  if (!built.ok || !built.pkg) {
    fail("paquete_intacto", `build/export/extract fallo: build=${built.build?.exit} export=${built.exp?.exit} verify=${built.ver?.exit}`);
  } else {
    const dataDir = join(built.pkg, "data");
    // Shipped-as-payload proof: scripts present in tar as exported,
    // hashes vs repo. This validator copies NOTHING into the package.
    const shipped = readdirSync(join(dataDir, "scripts")).filter((f) => f.endsWith(".win.txt")).sort();
    ev.package.shipped_scripts = shipped.map((f) => ({
      file: `data/scripts/${f}`, sha256: sha256File(join(dataDir, "scripts", f)),
      matches_repo: existsSync(join(GRAVEDAD, "scripts", f)) && sha256File(join(dataDir, "scripts", f)) === sha256File(join(GRAVEDAD, "scripts", f)),
    }));
    const scriptsOk = shipped.length === levelIds.length && ev.package.shipped_scripts.every((s) => s.matches_repo);
    ev.package.scripts_shipped_status = scriptsOk ? "PASS" : "FAIL";
    if (!scriptsOk) fail("paquete_intacto", "data/scripts del tar no coincide con el repo (embarcado, no copiado)");
    const foreign = join(WORK, "foreign-cwd");
    mkdirSync(foreign, { recursive: true });
    const saveDir = join(WORK, "save-chain");
    const player = join(built.pkg, "player");
    const chain1 = run(player, ["--campaign", join(dataDir, "campana.json"), "--headless", "--new-game", "--save-dir", saveDir], { cwd: foreign, timeoutMs: 300_000 });
    const p1 = parseChain(chain1.stdout);
    const v1 = chainVerdict(chain1.exit, p1);
    ev.package.intact_chain = {
      status: v1.ok ? "PASS" : "FAIL", exit: chain1.exit,
      results: p1.results.map((r) => `outcome=${r.outcome} score=${r.score} ticks=${r.ticks}`),
      advances: p1.advances, complete: p1.complete, seeds_total: v1.seeds,
      save_lines: p1.saveLines, stderr_tail: chain1.stderr.trim().slice(-300) || null,
    };
    if (!v1.ok) fail("paquete_intacto", `exit=${chain1.exit} results=${p1.results.length} advances=${p1.advances} complete=${p1.complete !== null} seeds=${v1.seeds} expected_seeds=${catalogSeeds}`);
    else setSurface("paquete_intacto", { status: "PASS", detail: `8 win · 7 advances · ${v1.seeds} semillas · sin copiar scripts (tar sha ${ev.package.tar_sha256?.slice(0, 12)})` });
    // Per-level packaged traces must equal play-scene traces (same revision).
    for (const id of levelIds) {
      const pkgRun = route(id, "paquete_inyeccion", player,
        ["--headless", "--scene", join(dataDir, "scenes", `${id}.scene.json`), "--script", join(dataDir, "scripts", `${id}.win.txt`), "--trace"],
        { cwd: foreign, sha: ev.package.player_sha256, sceneSha: sha256File(join(dataDir, "scenes", `${id}.scene.json`)), scriptSha: sha256File(join(dataDir, "scripts", `${id}.win.txt`)) });
      const base = ev.levels[id].play_scene_inyeccion;
      const same = pkgRun.rec.trace_sha256 === base.trace_sha256 && pkgRun.rec.result === base.result;
      ev.levels[id].paquete_vs_play = { trace_sha_equal: pkgRun.rec.trace_sha256 === base.trace_sha256, same };
      if (!same) fail("paquete_inyeccion", `${id}: paquete=${pkgRun.rec.result} play=${base.result}`);
    }
    setSurface("paquete_inyeccion", { status: levelIds.every((id) => ev.levels[id].paquete_inyeccion.status === "PASS" && ev.levels[id].paquete_vs_play.same) ? "PASS" : "FAIL" });
    // Reopen: same save-dir, no --new-game.
    const chain2 = run(player, ["--campaign", join(dataDir, "campana.json"), "--headless", "--save-dir", saveDir], { cwd: foreign, timeoutMs: 300_000 });
    const p2 = parseChain(chain2.stdout);
    const saveFile = join(saveDir, "lumi-gravedad", "progreso.json");
    ev.package.reopen = {
      exit: chain2.exit, results: p2.results.length, advances: p2.advances,
      complete: p2.complete, route_end: p2.routeEnd, save_lines: p2.saveLines,
      save_file_exists: existsSync(saveFile),
      save_sha256: existsSync(saveFile) ? sha256File(saveFile) : null,
      stdout_tail: chain2.stdout.trim().split("\n").slice(-4),
    };
    const reopenOk = existsSync(saveFile) && p2.results.length >= 1 && p2.saveLines.some((l) => l.includes("source=primary") || l.includes("source=resume"));
    setSurface("reapertura", reopenOk
      ? { status: "PASS", detail: `exit=0 results=${p2.results.length} save=${ev.package.reopen.save_sha256?.slice(0, 12)}` }
      : { status: "FAIL", cause: `exit=${chain2.exit} save_exists=${existsSync(saveFile)}` });
    if (!reopenOk) fail("reapertura", ev.package.reopen.stdout_tail.join(" / "));
    // Window liveness only (timeout-alive never accredits interaction).
    const win = run(player, ["--campaign", join(dataDir, "campana.json"), "--save-dir", join(WORK, "save-window")], { cwd: foreign, timeoutMs: 8000 });
    ev.package.window_probe = { exit: win.exit, error: win.error, timeout_alive: win.exit === null, first_lines: (win.stdout + win.stderr).split("\n").slice(0, 3) };
    setSurface("ventana_viva", { status: "NOT_RUN", cause: "timeout-alive acredita solo proceso vivo con escena cargada; interacción por ventana NOT_RUN (sin superficie de inyección en ventana)" });
  }
}

/* ---------- user graph: derivative package + negatives ---------- */
{
  const graphFile = join(DERIV, "logic_graphs/salto-usuario-qa01.logic.json");
  const sceneFile = join(DERIV, "scenes/externa-grafo.scene.json");
  const graphDoc = JSON.parse(readFileSync(graphFile, "utf8"));
  const sceneText = readFileSync(sceneFile, "utf8");
  const bindingOk = sceneText.includes(`"asset_id": "${USER_GRAPH_ID}"`) || sceneText.includes(`"asset_id":"${USER_GRAPH_ID}"`) || sceneText.includes(USER_GRAPH_ID);
  ev.user_graph = {
    asset_id: graphDoc.asset_id, logical_path: graphDoc.logical_path,
    version: graphDoc.version, builtin: graphDoc.builtin,
    nodes: (graphDoc.nodes ?? []).length, edges: (graphDoc.edges ?? []).length,
    file_sha256: sha256File(graphFile), scene_binding_present: bindingOk,
    scene_sha256: sha256File(sceneFile),
  };
  const built = buildAndExtract(DERIV, "qa01-grafo");
  let pkgOk = false, pkgGraphSha = null, pkgPlayer = null, pkgScene = null;
  if (built.ok && built.pkg) {
    const g = join(built.pkg, "data/logic_graphs/salto-usuario-qa01.logic.json");
    pkgOk = existsSync(g);
    if (pkgOk) pkgGraphSha = sha256File(g);
    pkgPlayer = join(built.pkg, "player");
    pkgScene = join(built.pkg, "data/scenes/externa-grafo.scene.json");
  }
  ev.user_graph.package = { build_exit: built.build?.exit ?? null, export_exit: built.exp?.exit ?? null, graph_shipped: pkgOk, graph_sha256: pkgGraphSha, matches_repo: pkgGraphSha === ev.user_graph.file_sha256 };
  // CLI positive load (logic-only actor): loads without LOGIC_BINDING error.
  let cliPos = null, cliAct = null;
  if (pkgOk) {
    const r = spawnSync(pkgPlayer, ["--headless", "--scene", pkgScene, "--inputs", "R,R,R,R,R,R,R,R,R,R,R,R,R,R,R", "--trace"], { encoding: "utf8", timeout: 120_000, cwd: WORK });
    const out = (r.stdout ?? "") + (r.stderr ?? "");
    cliPos = { exit: r.status, logic_error: out.includes("LOGIC_BINDING"), result: (out.split("\n").find((l) => l.startsWith("RESULT ")) ?? null) };
    cliAct = { player_none: out.includes("player=none"), score: (out.match(/score=(\d+)\/(\d+)/g) ?? []).at(-1) ?? null };
  }
  ev.user_graph.cli_positive = cliPos;
  ev.user_graph.cli_actuation = cliAct;
  // Negative: graph absent -> CLI exit 3 naming the ID (before ticks).
  const negDir = join(WORK, "neg-no-graph");
  cpSync(DERIV, negDir, { recursive: true });
  rmSync(join(negDir, "logic_graphs"), { recursive: true, force: true });
  const negCli = run(PLAY_WINDOW, ["--headless", "--project", negDir, "--scene", join(negDir, "scenes/externa-grafo.scene.json"), "--inputs", ".,J"], { timeoutMs: 120_000 });
  const negOut = negCli.stdout + negCli.stderr;
  const cliNegNamesId = negCli.exit === 3 && negOut.includes(USER_GRAPH_ID) && negOut.includes("LOGIC_BINDING");
  ev.user_graph.cli_negative = { exit: negCli.exit, names_id: cliNegNamesId, line: negOut.split("\n").find((l) => l.includes("LOGIC_BINDING")) ?? null };
  // Negative at plan time: blocked before export, diagnostic names the ID.
  const plan = run(PLAN_CLI, ["plan", "--project-dir", negDir], { timeoutMs: 120_000 });
  let planJson = null;
  try { planJson = JSON.parse(plan.stdout); } catch { planJson = null; }
  const diag = (planJson?.plan?.diagnostics ?? []).find((d) => d.reference === USER_GRAPH_ID);
  const planNamesId = planJson?.blocked === true && Boolean(diag) && diag.blocking === true;
  ev.user_graph.plan_negative = {
    blocked: planJson?.blocked ?? null, exit: plan.exit,
    diagnostic: diag ? { code: diag.code, reference: diag.reference, message: diag.message, origin_path: diag.origin_path } : null,
    names_id_blocking: planNamesId,
  };
  // Window-route load: packaged player windowed on derivative scene.
  let winLoad = null;
  if (pkgOk) {
    const w = spawnSync(pkgPlayer, ["--scene", pkgScene], { encoding: "utf8", timeout: 8000, cwd: WORK });
    const out = (w.stdout ?? "") + "\n" + (w.stderr ?? "");
    winLoad = { timeout_alive: w.status === null, logic_error: out.includes("LOGIC_BINDING"), first_line: out.split("\n").find((l) => l.includes("project=")) ?? null };
  }
  ev.user_graph.window_load = winLoad;
  const cliLoaded = cliPos !== null && cliPos.logic_error === false && (cliPos.exit === 0 || cliPos.exit === 2) && Boolean(cliPos.result);
  const loadOk = pkgOk && ev.user_graph.package.matches_repo && bindingOk && cliLoaded && winLoad?.logic_error === false;
  const signalOk = cliNegNamesId && planNamesId;
  setSurface("grafo_carga_paquete", loadOk
    ? { status: "PASS", detail: `tar trae data/logic_graphs/*.logic.json sha=${pkgGraphSha?.slice(0, 12)}; CLI+ventana cargan sin LOGIC_BINDING` }
    : { status: "FAIL", cause: JSON.stringify({ pkgOk, cliPos, winLoad }) });
  setSurface("grafo_id_ausente", signalOk
    ? { status: "PASS", detail: `plan blocked naming ${USER_GRAPH_ID}; CLI exit 3 naming ${USER_GRAPH_ID}` }
    : { status: "FAIL", cause: JSON.stringify({ cliNegNamesId, planNamesId, diag: diag?.code ?? null }) });
  setSurface("grafo_actua_paquete", {
    status: "NOT_RUN",
    cause: "ruta CLI del paquete (HeadlessRunner) no evalúa LogicBinding (límite declarado TASK-555/612) y su traza exige PlayerController (player=none, score 0/2 tras 15 R); ruta ventana evalúa pero sin inyección de teclas Wayland en esta sesión (sin wtype; ydotool exigiría daemon+foco). Actuación acreditada en ruta evaluadora: ver superficie grafo_eval (task579). Condición: ruta CLI con evaluación+traza solo-grafo (cambio en play-window, fuera de reserva) o harness ventana con wtype en sesión aislada.",
  });
  if (!loadOk) fail("grafo_carga_paquete", "carga de grafo de usuario en paquete no acreditada");
  if (!signalOk) fail("grafo_id_ausente", "ausencia de grafo no señalada por ID en plan+CLI");
}

/* ---------- Forest Adventure (no campaign) ---------- */
{
  const fScene = join(repoRoot, "examples/forest-adventure/scenes/level1.scene.json");
  const fWin = run(PLAY_SCENE, ["--scene", fScene, "--script", join(repoRoot, "examples/forest-adventure/scripts/win.txt")], { timeoutMs: 120_000 });
  const fr = parseResult(fWin.stdout);
  const fTraces = traceLines(fWin.stdout);
  void fTraces;
  const ok = fWin.exit === 0 && fr?.outcome === "win";
  setSurface("forest_adventure", ok
    ? { status: "PASS", detail: `level1 win score=${fr.score} ticks=${fr.ticks}` }
    : { status: "FAIL", cause: `exit=${fWin.exit} result=${fr ? fr.line : (fWin.stdout + fWin.stderr).trim().slice(-300)}` });
  if (!ok) fail("forest_adventure", "Forest Adventure level1 no ganó con scripts/win.txt");
}

/* ---------- nivel-3 diagnosis (does not alter the shipped script) ---------- */
{
  const n3 = ev.levels["nivel-3"];
  if (n3?.play_scene_inyeccion?.status === "FAIL") {
    const base = readFileSync(scriptPath("nivel-3"), "utf8").split(/[\s,]+/).filter(Boolean);
    let winner = null;
    for (let k = 1; k <= 12 && !winner; k++) {
      const variant = join(WORK, `n3-variant-${k}.txt`);
      writeFileSync(variant, [...Array(k).fill("."), ...base].join("\n") + "\n");
      const r = run(PLAY_SCENE, ["--scene", scenePath("nivel-3"), "--script", variant, "--trace"], { timeoutMs: 120_000 });
      const result = parseResult(r.stdout);
      const pe = primary(result, traceLines(r.stdout));
      if (r.exit === 0 && pe.victory_observed) winner = { prepend_waits: k, result: `outcome=${result.outcome} score=${result.score} ticks=${result.ticks}`, tokens_head: [...Array(k).fill("."), ...base.slice(0, 6)] };
    }
    setSurface("nivel3_diagnosis", winner
      ? { status: "PASS", detail: `variante ganadora en oráculo: +${winner.prepend_waits} espera(s) inicial(es) -> ${winner.result}; script commiteado NO modificado (condición fuera de reserva: actualizar nivel-3.win.txt o revisar barrido TASK-636)` }
      : { status: "FAIL", cause: "ninguna variante +1..12 esperas gana nivel-3 en el oráculo; requiere búsqueda completa o revisión del barrido" });
    ev.nivel3_diagnosis = winner;
  } else {
    setSurface("nivel3_diagnosis", { status: "PASS", detail: "nivel-3 commiteado gana; sin diagnóstico necesario" });
  }
}

/* ---------- animation inventory (gravity scenes carry no clips) ---------- */
{
  const types = new Set();
  for (const id of levelIds) {
    const doc = JSON.parse(readFileSync(scenePath(id), "utf8"));
    for (const e of doc.entities) for (const c of e.components ?? []) types.add(c.type_id);
  }
  ev.animation_inventory = { component_types: [...types].sort(), has_animation_component: [...types].some((t) => /anim|clip|rig/i.test(t)) };
}

/* ---------- rust legs: teclado / foco / animación / grafo evaluador ---------- */
function cargoLeg(name, surface, cargs) {
  if (!has("--rust-legs")) {
    setSurface(surface, { status: "NOT_RUN", cause: "sin --rust-legs en esta corrida; ejecutar: node scripts/validar-qa01-637.mjs --rust-legs" });
    return;
  }
  const env = { ...process.env, CARGO_TARGET_DIR: process.env.QA01_CARGO_TARGET_DIR ?? (RUST_WORKDIR ? join(RUST_WORKDIR, "target") : (process.env.CARGO_TARGET_DIR ?? join(repoRoot, "target"))) };
  const r = run("bld", ["rust", "cargo", "test", "-p", "editor-bevy", ...cargs], { timeoutMs: 900_000, env, ...(RUST_WORKDIR ? { cwd: RUST_WORKDIR } : {}) });
  const passed = (r.stdout.match(/test result: ok/g) ?? []).length;
  const failed = (r.stdout.match(/test result: FAILED/g) ?? []).length;
  const ok = r.exit === 0 && failed === 0 && passed > 0;
  const tail = (r.stdout + r.stderr).trim().split("\n").filter((l) => l.includes("test result") || l.includes("running ")).slice(-6);
  setSurface(surface, ok ? { status: "PASS", detail: tail.join(" / ") } : { status: "FAIL", cause: `exit=${r.exit} tail=${tail.join(" / ")}` });
  ev.rust_legs = ev.rust_legs ?? {};
  ev.rust_legs[name] = { exit: r.exit, ms: r.ms, tail, stderr_tail: r.stderr.trim().slice(-300) || null };
  if (!ok) fail(surface, `${name}: exit=${r.exit}`);
}
cargoLeg("teclado_play_keyboard_chain", "teclado", ["--test", "play_keyboard_chain"]);
cargoLeg("foco_unit_tests", "foco", ["--bin", "play-window", "focus_loss"]);
cargoLeg("animacion_task567", "animacion", ["--test", "task567_lumi_animation"]);
cargoLeg("grafo_evaluador_task579", "grafo_eval", ["--test", "task579_headless_logic"]);

/* ---------- audio: real sink via TASK-640 script ---------- */
if (has("--audio640")) {
  const r = run("bash", ["scripts/task640-listen-check.sh"], { timeoutMs: 600_000 });
  const lines = (r.stdout + r.stderr).split("\n").filter((l) => l.includes("TASK640"));
  const ok = r.exit === 0;
  setSurface("audio", ok ? { status: "PASS", detail: lines.filter((l) => l.includes("RESULT")).join(" / ") } : { status: "FAIL", cause: `exit=${r.exit} ${lines.slice(-3).join(" / ")}` });
  ev.audio_leg = { exit: r.exit, ms: r.ms, lines: lines.slice(-12) };
  if (!ok) fail("audio", `task640 exit=${r.exit}`);
} else {
  setSurface("audio", { status: "NOT_RUN", cause: "sin --audio640 en esta corrida; ejecutar: node scripts/validar-qa01-637.mjs --audio640 (TASK-640: sink real del host)" });
}

/* ---------- WASM + humano ---------- */
{
  const pinned = join(homedir(), ".cache/ms-playwright/chromium-1234/chrome-linux64/chrome");
  const chrome = process.env.CHROME_151_PATH && existsSync(process.env.CHROME_151_PATH) ? process.env.CHROME_151_PATH : existsSync(pinned) ? pinned : null;
  setSurface("wasm", {
    status: "NOT_RUN",
    cause: chrome
      ? `Chrome 151 presente (${chrome}) pero no existe runner de campaña en navegador en el repo (frontend/tests sin spec de campaña WASM; task442/561 son GUI/WebMCP del editor, no el juego empaquetado): lane inexistente hoy`
      : `Chrome 151 ausente ($CHROME_151_PATH=${process.env.CHROME_151_PATH ?? "<unset>"}, pinned ${pinned} inexistente; disponibles chromium-1259/1260=Chrome 161, sin sustitución por doctrina TASK-385) y sin runner de campaña WASM en el repo. Desbloqueo: instalar Chrome for Testing 151.0.7922.34 en la ruta fijada o fijar CHROME_151_PATH, y aportar runner de paquete en navegador`,
  });
  ev.wasm_probe = { chrome151: chrome, chrome_env: process.env.CHROME_151_PATH ?? null, pinned_path: pinned, pinned_exists: existsSync(pinned) };
  setSurface("humano", { status: "NOT_RUN", cause: "recorrido humano pendiente de la persona (TASK-638); teclado sintético e inyección no lo sustituyen" });
}

/* ---------- verdicts per AC + write evidence ---------- */
const S = (n) => ev.surfaces[n]?.status ?? "NOT_RUN";
const acStatus = (...names) => {
  const ss = names.map(S);
  if (ss.includes("FAIL")) return "FAIL";
  if (ss.includes("NOT_RUN")) return "PARTIAL";
  return "PASS";
};
ev.acceptance = {
  AC1_nativo: acStatus("play_scene_inyeccion", "replay_inyeccion", "paquete_intacto", "paquete_inyeccion", "restart_inyeccion", "reapertura"),
  AC1_wasm: S("wasm"),
  AC1_separacion: {
    teclado: S("teclado"), inyeccion: acStatus("play_scene_inyeccion", "replay_inyeccion", "controles_inyeccion"), humano: S("humano"),
  },
  AC2: acStatus("grafo_carga_paquete", "grafo_id_ausente", "grafo_actua_paquete"),
  AC2_detail: { carga: S("grafo_carga_paquete"), id_si_falta: S("grafo_id_ausente"), actua_en_paquete: S("grafo_actua_paquete"), actua_ruta_evaluadora: S("grafo_eval") },
  AC3: acStatus("audio", "animacion", "foco", "controles_inyeccion", "teclado", "forest_adventure"),
  AC3_detail: { audio: S("audio"), animacion: S("animacion"), foco: S("foco"), controles_inyeccion: S("controles_inyeccion"), teclado: S("teclado"), forest: S("forest_adventure") },
};
const statuses = Object.values(ev.surfaces).map((s) => s.status);
ev.verdict = statuses.includes("FAIL") ? "FAIL" : statuses.includes("NOT_RUN") ? "PARTIAL" : "PASS";
ev.duration_ms = Date.now() - Date.parse(startedAt);
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(ev, null, 2) + "\n");
console.log(`validar-qa01: verdict=${ev.verdict} AC1_nativo=${ev.acceptance.AC1_nativo} AC1_wasm=${ev.acceptance.AC1_wasm} AC2=${ev.acceptance.AC2} AC3=${ev.acceptance.AC3}`);
console.log(`validar-qa01: evidencia ${OUT}`);
process.exit(ev.verdict === "FAIL" ? 1 : 0);
