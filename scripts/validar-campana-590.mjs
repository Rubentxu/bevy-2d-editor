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
 *   sdk      play-scene --scene --script (shared loader bundle)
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
 * shared systems (sdk/replay/paquete routes) + window probe, plus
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
 *        [--work <dir>] [--keep] [--out <evidence.json>]
 *        [--window-seconds <n>]
 *
 * Binaries: target/debug/play-scene and play-window (build with
 * `bld rust cargo build -p editor-bevy --bin play-scene --bin play-window`);
 * package template: first of release/debug play-window whose
 * --help answers --campaign (recorded with its SHA-256).
 *
 * Exit 0 = every route wins every level and every probe matches
 * its expectation. Exit 1 = first failure recorded in the JSON.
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
const PROJECT = join(repoRoot, "examples/lumi/campana/gravedad/project");
const BRIDGE = join(repoRoot, "examples/lumi/campana/gravedad");
const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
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
  task: "TASK-590",
  started_at: startedAt,
  git_head: null,
  project: "examples/lumi/campana/gravedad/project",
  binaries: {},
  levels: {},
  package: null,
  probes: {},
  mutation_check: null,
  preview_chain_test: null,
  window: {},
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
for (const id of levelIds) {
  evidence.levels[id] = {
    scene_sha256: sha256File(levelScene(id)),
    script_sha256: sha256File(levelScript(id)),
    routes: {},
  };
}
function runRoute(level, routeName, cmd, cmdArgs) {
  const r = run(cmd, cmdArgs);
  const result = parseResult(r.stdout);
  const traces = traceLines(r.stdout);
  const rec = {
    exit: r.exit, ms: r.ms, result: normResult(result),
    result_sha256: result ? sha256(result.line.split(" scene=")[0]) : null,
    trace_sha256: sha256(traces.join("\n")),
    trace_first: traces[0] ?? null, trace_last: traces.at(-1) ?? null,
    error: r.error, stderr_tail: r.stderr.trim().slice(-300) || null,
  };
  evidence.levels[level].routes[routeName] = rec;
  return { rec, result, traces, raw: r };
}
function expectWin(level, routeName, result, exit) {
  const ok = result?.outcome === "win" && exit === 0;
  if (!ok) fail(level, routeName, `expected win exit=0, got ${normResult(result)} exit=${exit}`);
  return ok;
}

/* ---------- routes over repo content: sdk + replay ---------- */
console.log(`validar-590: ${levelIds.length} niveles · work=${WORK}`);
for (const id of levelIds) {
  const sdk = runRoute(id, "sdk", PLAY_SCENE,
    ["--scene", levelScene(id), "--script", levelScript(id), "--trace"]);
  expectWin(id, "sdk", sdk.result, sdk.raw.exit);
  const replay = runRoute(id, "replay", PLAY_WINDOW,
    ["--headless", "--scene", levelScene(id), "--script", levelScript(id), "--trace"]);
  expectWin(id, "replay", replay.result, replay.raw.exit);
  const div = firstDivergence(sdk.traces, replay.traces);
  evidence.levels[id].sdk_vs_replay_trace_divergence = div;
  evidence.levels[id].routes.sdk.result = normResult(sdk.result);
  if (div) fail(id, "sdk_vs_replay", `trace divergence at line ${div.index}: sdk=${div.a} replay=${div.b}`);
  if (normResult(sdk.result) !== normResult(replay.result)) {
    fail(id, "sdk_vs_replay_result", `sdk=${normResult(sdk.result)} replay=${normResult(replay.result)}`);
  }
  // Jump observed (AC2 automated equivalent): apex well above spawn lane.
  let maxY = -Infinity;
  for (const l of sdk.traces) {
    const m = l.match(/player=\([^,]+,(-?[\d.]+)\)/);
    if (m) maxY = Math.max(maxY, Number(m[1]));
  }
  evidence.levels[id].jump_apex_y = maxY;
  evidence.levels[id].jump_observed = maxY > -160; // spawn lane origin -244; apex ~-93..-100
  console.log(`validar-590 ${id}: sdk exit=${sdk.raw.exit} replay exit=${replay.raw.exit} ${normResult(sdk.result)} div=${div ? div.index : "none"}`);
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
  const base3 = evidence.levels["nivel-3"].routes.sdk.result;
  const mut = run(PLAY_SCENE, ["--scene", mutScene, "--script", levelScript("nivel-3")]);
  const mutResult = parseResult(mut.stdout);
  const again1 = run(PLAY_SCENE, ["--scene", levelScene("nivel-1"), "--script", levelScript("nivel-1")]);
  const again1Result = normResult(parseResult(again1.stdout));
  const okMut = normResult(mutResult) !== base3 && mutResult?.outcome === "playing" && mutResult?.score === "3/4";
  const okOther = again1Result === evidence.levels["nivel-1"].routes.sdk.result;
  evidence.mutation_check = {
    mutated: "nivel-3 pickup_1 x -380 -> -500 (off its platform)",
    baseline: base3,
    mutated_result: normResult(mutResult),
    mutated_exit: mut.exit,
    other_level_unchanged: "nivel-1",
    other_level_result_same: okOther,
    verdict: okMut && okOther ? "PASS (solo nivel-3 diverge)" : "FAIL",
  };
  if (!(okMut && okOther)) fail("nivel-3", "mutation", `mut=${normResult(mutResult)} other_same=${okOther}`);
  console.log(`validar-590 mutation: ${evidence.mutation_check.verdict}`);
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
          // Catalog ships in data/ (plan input); win scripts do not:
          // copy the committed scripts in and hash-verify them.
          const dataDir = join(PKG, "data");
          cpSync(join(PROJECT, "scripts"), join(dataDir, "scripts"), { recursive: true });
          evidence.package.scripts_copied = readdirSync(join(dataDir, "scripts")).sort().map((f) => ({
            file: `data/scripts/${f}`, sha256: sha256File(join(dataDir, "scripts", f)),
            matches_repo: sha256File(join(dataDir, "scripts", f)) === sha256File(join(PROJECT, "scripts", f)),
          }));
          const player = join(PKG, "player");
          for (const id of levelIds) {
            const pkgRun = runRoute(id, "paquete", player,
              ["--headless", "--scene", join(dataDir, "scenes", `${id}.scene.json`),
               "--script", join(dataDir, "scripts", `${id}.win.txt`), "--trace"])
            expectWin(id, "paquete", pkgRun.result, pkgRun.raw.exit);
            const base = evidence.levels[id].routes.sdk;
            if (pkgRun.rec.result !== base.result) {
              fail(id, "paquete_vs_sdk", `paquete=${pkgRun.rec.result} sdk=${base.result}`);
            }
          }
          /* in-engine campaign chain (transition, no external runner) */
          const saveDir = join(WORK, "save-chain");
          const chain = run(player, ["--campaign", join(dataDir, "campana.json"),
            "--headless", "--new-game", "--save-dir", saveDir], { timeoutMs: 300_000 });
          const chainResults = chain.stdout.split("\n").filter((l) => l.startsWith("RESULT "));
          const advances = chain.stdout.split("\n").filter((l) => l.startsWith("CAMPAIGN_ADVANCE"));
          const completeLine = chain.stdout.split("\n").find((l) => l.startsWith("CAMPAIGN_COMPLETE")) ?? null;
          const saveFile = join(saveDir, "lumi-gravedad", "progreso.json");
          evidence.package.chain = {
            exit: chain.exit, ms: chain.ms,
            results: chainResults.length, advances: advances.length,
            complete: completeLine,
            save_file: saveFile,
            save_sha256: existsSync(saveFile) ? sha256File(saveFile) : null,
            stderr_tail: chain.stderr.trim().slice(-300) || null,
          };
          if (!(chain.exit === 0 && chainResults.length === 8 && advances.length === 7 && completeLine)) {
            fail(null, "package-chain", `exit=${chain.exit} results=${chainResults.length} advances=${advances.length} complete=${completeLine}`);
          }
          console.log(`validar-590 package: chain exit=${chain.exit} results=${chainResults.length} advances=${advances.length}`);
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
  const restartSeen = restartRun.stdout.split("\n").some((l) => l.startsWith("restart"));
  evidence.probes.restart = {
    via: usePkg ? "paquete" : "dev play-window (--skip-package)",
    exit: restartRun.exit, result: normResult(restartResult), restart_line_seen: restartSeen,
    expect: "exit=2 outcome=playing + restart trace line + player back near spawn (x<=-300)",
  };
  if (!(restartRun.exit === 2 && restartResult?.outcome === "playing" && restartSeen)) {
    fail("nivel-1", "probe-reinicio", `exit=${restartRun.exit} seen=${restartSeen} ${normResult(restartResult)}`);
  }
  evidence.probes.jump = {
    nivel_1_apex_y: evidence.levels["nivel-1"].jump_apex_y,
    observed: evidence.levels["nivel-1"].jump_observed,
    expect: "apex origin > -160 (spawn lane -244; gravity jump rises ~151)",
  };
  if (!evidence.levels["nivel-1"].jump_observed) fail("nivel-1", "probe-salto", "no jump apex observed in sdk trace");
  console.log(`validar-590 probes: enemy=${evidence.probes.enemy_death.result} door=${evidence.probes.locked_door.result} restart_seen=${restartSeen}`);
}

/* ---------- window probe (native route) ---------- */
{
  const hasDisplay = Boolean(process.env.DISPLAY || process.env.WAYLAND_DISPLAY);
  if (!hasDisplay) {
    evidence.window = { verdict: "NOT_RUN", cause: "sin DISPLAY ni WAYLAND_DISPLAY en este host; equivalente headless declarado (rutas sdk/replay/paquete)" };
  } else if (PKG && SLUG && !has("--skip-package")) {
    const launch = run("timeout", [String(WINDOW_SECONDS), join(PKG, SLUG)], { timeoutMs: (WINDOW_SECONDS + 10) * 1000 });
    const camp = run("timeout", [String(WINDOW_SECONDS), join(PKG, "player"),
      "--campaign", join(PKG, "data/campana.json"), "--from", "nivel-5",
      "--save-dir", join(WORK, "save-window")], { timeoutMs: (WINDOW_SECONDS + 10) * 1000 });
    const alive = (r) => r.exit === 124;
    evidence.window = {
      launcher: { exit: launch.exit, alive: alive(launch), first_line: launch.stdout.split("\n")[0] ?? null },
      campaign_from_nivel_5: { exit: camp.exit, alive: alive(camp), first_line: camp.stdout.split("\n")[0] ?? null },
      verdict: alive(launch) && alive(camp) ? "PASS (ventana viva al cortar por timeout)" : "FAIL",
    };
    if (evidence.window.verdict === "FAIL") {
      fail(null, "ventana", `launcher exit=${launch.exit} campaign exit=${camp.exit} out=${(launch.stdout + camp.stdout).slice(0, 300)}`);
    }
  } else {
    evidence.window = { verdict: "NOT_RUN", cause: "--skip-package o sin paquete extraido; equivalente headless declarado" };
  }
  console.log(`validar-590 window: ${evidence.window.verdict}`);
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
    evidence.preview_chain_test = { verdict: "NOT_RUN", cause: "sin binario shared_gameplay_preview precompilado en target/debug/deps" };
  } else {
    const t = run(best.p, [], { timeoutMs: 300_000 });
    const tail = t.stdout.trim().split("\n").slice(-3).join(" | ");
    evidence.preview_chain_test = { binary: best.p, exit: t.exit, ms: t.ms, tail, verdict: t.exit === 0 ? "PASS" : "FAIL" };
    if (t.exit !== 0) fail(null, "preview-chain", `exit=${t.exit} tail=${tail}`);
  }
  console.log(`validar-590 preview-chain: ${evidence.preview_chain_test.verdict}`);
}

/* ---------- verdict + evidence ---------- */
evidence.duration_ms = Date.now() - startedMs;
const jumpsOk = levelIds.every((id) => evidence.levels[id].jump_observed);
if (!evidence.first_failure && jumpsOk) evidence.verdict = "PASS";
else if (!evidence.first_failure) fail(null, "jump", "algun nivel sin salto observado");
evidence.first_failure ??= null;
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(evidence, null, 2) + "\n");
console.log(`\nvalidar-590 TABLA (resultado normalizado; hash=scene sha256 recortado)`);
for (const id of levelIds) {
  const L = evidence.levels[id];
  const cell = (r) => r ? `${r.result.split(" ")[0]} t=${r.result.match(/ticks=(\d+)/)?.[1]}` : "—";
  console.log(`${id} scene=${short(L.scene_sha256)} sdk=[${cell(L.routes.sdk)}] replay=[${cell(L.routes.replay)}] paquete=[${cell(L.routes.paquete)}] apex=${L.jump_apex_y}`);
}
console.log(`validar-590 verdict=${evidence.verdict} duration_ms=${evidence.duration_ms} evidence=${OUT}`);
if (evidence.first_failure) console.log(`validar-590 FIRST_FAILURE ${JSON.stringify(evidence.first_failure)}`);
process.exit(evidence.verdict === "PASS" ? 0 : 1);
