#!/usr/bin/env node
/**
 * comparar-nivel3-rutas.mjs — TASK-667 (R24-15a) cross-route contrast.
 *
 * Compares the SAME intention (the TASK-643 winning script of a
 * gravity-campaign level, nivel-3 by default) across the three
 * injection routes over ONE recorded revision, in the taxonomy of
 * scripts/validar-qa01-637.mjs (TASK-637):
 *
 *   play              play-scene (dev binary, rebuilt)
 *                     --scene --script --trace
 *   player            play-window (dev binary, rebuilt)
 *                     --headless --scene --script --trace
 *   ejecutor_rust_cli play-window RELEASE binary (rebuilt; the
 *                     `player` template role) run DIRECTLY
 *                     --headless --scene --script --trace.
 *                     No tar is built or touched: the exported
 *                     package stays untouched (TASK-667 reserve).
 *
 * Annex surfaces (declared, never folded into the contrast):
 *   playtest_cli_replay editor-playtest-cli verifies recorded
 *                     replay JSON; it has no recording surface from
 *                     .win.txt and no nivel-3 replay exists, so
 *                     the route is NOT_RUN with that cause (probe:
 *                     binary --version + usage listing). Condition:
 *                     a record subcommand/runner in that CLI.
 *   ventana_player    windowed play-window interaction: the
 *                     product contract forbids --script/--inputs
 *                     without --headless (window reads the real
 *                     keyboard), so there is no injection surface
 *                     to feed; declared NOT_RUN (condition: a
 *                     synthetic-key harness with focus, e.g.
 *                     wtype/ydotool in an isolated session).
 *   humano            NOT_RUN (TASK-638, pending the person);
 *                     synthetic injection never substitutes it.
 *
 * COMMON TRACE (one per level, same for every route):
 *   revision  git HEAD + dirty lines (crates/scripts/project) +
 *             sha256 of each binary, scene and script.
 *   reglas    simulation_rules_version declared by the scene
 *             (absent = sim-rules-v1-10hz), tick_dt_secs and
 *             steps_per_token (100 ms token expansion:
 *             sim-rules-v1-10hz -> 1 step of 0.1 s,
 *             sim-rules-v2-60hz -> 6 steps of 1/60 s; first step
 *             carries the token, later steps release jump —
 *             SimulationRulesVersion::expand_token).
 *   entrada   script tokens under the shared grammar of
 *             crates/editor-bevy/src/play_script.rs (TASK-659):
 *             whitespace/comma separated, case-insensitive,
 *             per line the first `#` opens a comment to
 *             end-of-line (TASK-685 semantics, mirrored in
 *             TASK-693), RESTART is an action.
 *   tick      TWO distinct counters, never conflated:
 *             tick_token (the trace `tick=` / RESULT `ticks`:
 *             counts executed TOKENS of the current segment)
 *             and paso_fisico (cumulative executed physics
 *             steps: tick_token * steps_per_token when the
 *             token completed; in the terminal token feeding
 *             stops at the first terminal step, so the exact
 *             step is reported as an interval
 *             [(tick_token-1)*steps+1 .. tick_token*steps]).
 *   progreso  per executed token: player position, score and
 *             outcome; plus the RESULT line per route.
 *
 * VERDICTS: a route is PASS only with primary executed evidence
 * (exit 0, RESULT win with score == catalog pickup_count, one
 * trace tick line per declared token tick, full-score final
 * trace row). Executed-without-evidence or a pairwise first
 * divergence is FAIL; never-attempted is NOT_RUN and never
 * inherits another route's result (pairwise comparison runs
 * only over executed routes). The first divergence names the
 * routes, row index, token tick, field and both values.
 *
 * The catalog drives the level set: --level nivel-3 (default),
 * --all for the eight levels, --levels a,b. No script is copied;
 * the committed scripts/<id>.win.txt beside campana.json run
 * as-is, exactly as in TASK-637. Levels and human game stay
 * independent: each level contrasts on its own, and `humano`
 * is a separate NOT_RUN surface.
 *
 * Usage:
 *   node scripts/comparar-nivel3-rutas.mjs [--all|--levels a,b]
 *        [--skip-build] [--out <evidence.json>] [--self-test]
 * Binaries are REBUILT from the current tree first (bld rust
 * cargo build; --skip-build reuses target/ but records hashes).
 * Exit 0 = no FAIL among executed legs; 1 = FAIL; 2 = usage.
 * Evidence JSON always written (default:
 * target/comparar-rutas-667.json).
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";

import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "..");
const GRAVEDAD = join(repoRoot, "examples/lumi/campana/gravedad/project");
const args = process.argv.slice(2);
const has = (n) => args.includes(n);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const OUT = resolve(opt("--out", join(repoRoot, "target/comparar-rutas-667.json")));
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
const scorePair = (s) => {
  const m = String(s ?? "").match(/^(\d+)\/(\d+)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
};

/* ---------- shared grammar (mirror of play_script.rs, TASK-659;
 * comment semantics TASK-685 mirrored in TASK-693: per line, the
 * first '#' starts a comment running to end-of-line — trailing
 * comments after tokens and '#' glued to a token both cut there;
 * no valid token contains '#', so no quoting/escaping is needed.
 * The single corpus shared with Rust and the agentic comparator
 * is crates/editor-bevy/play_script_corpus.json; --self-test pins
 * this mirror to it.) ---------- */
const GRAMMAR = new Set(["L", "LEFT", "R", "RIGHT", "J", "JUMP", "RJ", "LJ", ".", "-", "NONE", "RESTART"]);
function parseEntrada(scriptText) {
  const tokens = [];
  for (const line of scriptText.split(/\r\n|\r|\n/)) {
    const hash = line.indexOf("#");
    const code = hash >= 0 ? line.slice(0, hash) : line;
    for (const raw of code.split(/[\s,]+/)) {
      if (!raw) continue;
      tokens.push(raw.toUpperCase());
    }
  }
  return tokens;
}
const RULES = {
  "sim-rules-v1-10hz": { tick_dt_secs: 0.1, steps_per_token: 1 },
  "sim-rules-v2-60hz": { tick_dt_secs: 1 / 60, steps_per_token: 6 },
};
function declaredRules(sceneDoc) {
  const id = sceneDoc.simulation_rules_version ?? "sim-rules-v1-10hz";
  const r = RULES[id];
  return r ? { id, ...r } : { id, error: `unknown simulation rules version '${id}'` };
}

/* ---------- common-trace rows from one route stdout ---------- */
function parseTraceLines(stdout) {
  const out = [];
  for (const l of stdout.split("\n")) {
    let m = l.match(/^tick=(\d+) player=(\S+) score=(\d+)\/(\d+) outcome=(\S+)$/);
    if (m) { out.push({ kind: "tick", tick_token: Number(m[1]), player: m[2], score: `${m[3]}/${m[4]}`, outcome: m[5], raw: l }); continue; }
    m = l.match(/^restart score=(\d+) outcome=(\S+)$/);
    if (m) out.push({ kind: "restart", score: `${m[1]}/0`, outcome: m[2], raw: l });
  }
  return out;
}
/* Align parsed trace lines to entrada actions exactly as both
 * drivers walk them: RESTART resets the segment counter, tick
 * tokens after a terminal outcome are skipped (no trace row). */
function buildRows(tokens, parsed, stepsPerToken) {
  const rows = [];
  const problems = [];
  let seg = 0, segTicks = 0, terminal = false, ti = 0, skipped = 0;
  for (const token of tokens) {
    if (token === "RESTART") {
      const p = parsed[ti++];
      if (!p || p.kind !== "restart") problems.push(`RESTART sin línea restart en posición ${ti}`);
      rows.push({ kind: "restart", segmento: seg, token });
      seg++; segTicks = 0; terminal = false;
      continue;
    }
    if (terminal) { skipped++; continue; }
    const p = parsed[ti++];
    if (!p || p.kind !== "tick") { problems.push(`token ${token}: falta fila tick en posición ${ti}`); continue; }
    segTicks++;
    if (p.tick_token !== segTicks) problems.push(`tick_token=${p.tick_token} != esperado ${segTicks} en token ${token}`);
    const isTerminal = p.outcome !== "playing";
    const paso = isTerminal
      ? { exacto: false, min: (segTicks - 1) * stepsPerToken + 1, max: segTicks * stepsPerToken }
      : { exacto: true, valor: segTicks * stepsPerToken };
    rows.push({
      kind: "tick", segmento: seg, tick_token: p.tick_token, token,
      paso_fisico: paso, player: p.player, score: p.score, outcome: p.outcome,
    });
    if (isTerminal) terminal = true;
  }
  if (ti < parsed.length) problems.push(`${parsed.length - ti} fila(s) de traza sin token`);
  return { rows, problems, skipped_tokens_after_terminal: skipped };
}
function primaryEvidence(result, rows) {
  const tickRows = rows.filter((r) => r.kind === "tick");
  let prev = null, pickups = 0;
  for (const r of tickRows) {
    const s = scorePair(r.score);
    if (s) { if (prev !== null && s[0] > prev) pickups += s[0] - prev; prev = s[0]; }
  }
  const declared = Number.parseInt(result?.ticks ?? "", 10);
  const pair = scorePair(result?.score);
  const last = tickRows.at(-1);
  const consumed = Number.isFinite(declared) && declared > 0 && tickRows.length === declared &&
    last && last.outcome === "win" && last.score === result?.score;
  return {
    declared_outcome: result?.outcome ?? null,
    declared_score: result?.score ?? null,
    declared_ticks: Number.isFinite(declared) ? declared : null,
    trace_tick_rows: tickRows.length, trace_consumed: Boolean(consumed),
    pickup_contact_events: pickups,
    victory_observed: Boolean(result?.outcome === "win" && pair && pair[0] === pair[1] && consumed && pickups >= pair[1]),
  };
}
/* First pairwise divergence over common rows + RESULT identity. */
const ROW_FIELDS = ["segmento", "tick_token", "token", "player", "score", "outcome"];
function firstDivergenceRows(aRows, bRows) {
  const n = Math.max(aRows.length, bRows.length);
  for (let i = 0; i < n; i++) {
    const a = aRows[i], b = bRows[i];
    if (!a || !b) return { indice: i, campo: "filas", tick_token: (a ?? b).tick_token ?? null, a: a ?? null, b: b ?? null };
    if (a.kind !== b.kind) return { indice: i, campo: "kind", tick_token: a.tick_token ?? null, a: a.kind, b: b.kind };
    if (a.kind === "restart") { if (a.token !== b.token) return { indice: i, campo: "token", tick_token: null, a: a.token, b: b.token }; continue; }
    for (const f of ROW_FIELDS) {
      if (a[f] !== b[f]) return { indice: i, campo: f, tick_token: a.tick_token, a: a[f], b: b[f] };
    }
    const pa = JSON.stringify(a.paso_fisico), pb = JSON.stringify(b.paso_fisico);
    if (pa !== pb) return { indice: i, campo: "paso_fisico", tick_token: a.tick_token, a: a.paso_fisico, b: b.paso_fisico };
  }
  return null;
}
function resultDivergence(ra, rb) {
  for (const f of ["outcome", "score", "ticks", "player"]) {
    if (ra?.[f] !== rb?.[f]) return { campo: f, a: ra?.[f] ?? null, b: rb?.[f] ?? null };
  }
  return null;
}

/* ---------- self-test of AC2 logic (same functions as real runs) ---------- */
function selfTest() {
  const steps = 6;
  const mkRow = (tick_token, token, player, score, outcome, exacto = true) => ({
    kind: "tick", segmento: 0, tick_token, token, player, score, outcome,
    paso_fisico: exacto ? { exacto: true, valor: tick_token * steps } : { exacto: false, min: (tick_token - 1) * steps + 1, max: tick_token * steps },
  });
  const A = [mkRow(1, ".", "(0,0)", "0/4", "playing"), mkRow(2, "R", "(10,0)", "1/4", "playing"), mkRow(3, "RJ", "(20,5)", "4/4", "win", false)];
  const B = structuredClone(A);
  const eqOk = firstDivergenceRows(A, B) === null;
  const C = structuredClone(A); C[1].player = "(99,0)";
  const div = firstDivergenceRows(A, C);
  const divOk = div?.campo === "player" && div?.tick_token === 2 && div?.indice === 1 && div?.a === "(10,0)" && div?.b === "(99,0)";
  const resDiv = resultDivergence({ outcome: "win", score: "4/4", ticks: "3", player: "(20,5)" }, { outcome: "win", score: "4/4", ticks: "3", player: "(20,6)" });
  const resOk = resDiv?.campo === "player";
  /* NOT_RUN route: excluded from pairwise set, keeps its own status. */
  const routes = [
    { name: "a", status: "PASS", rows: A, result: { outcome: "win", score: "4/4", ticks: "3", player: "(20,5)" } },
    { name: "b", status: "PASS", rows: B, result: { outcome: "win", score: "4/4", ticks: "3", player: "(20,5)" } },
    { name: "c", status: "NOT_RUN", rows: null, result: null },
  ];
  const executed = routes.filter((r) => r.status !== "NOT_RUN");
  const notRunOk = executed.length === 2 && routes[2].status === "NOT_RUN" && routes[2].rows === null &&
    firstDivergenceRows(executed[0].rows, executed[1].rows) === null;
  /* TASK-693 (successor of TASK-685): single corpus shared with
   * Rust (crates/editor-bevy/play_script_corpus.json) and with
   * scripts/comparar-nivel3-agentico.mjs. This mirror must
   * reproduce every script case (multi-word comments, trailing
   * comments, '#' glued to a token, commas, RESTART, CRLF), every
   * grammar token/alias and both negatives (unknown token,
   * unknown rules version). The avance-inicial probe is pinned
   * explicitly, exactly as in the agentic comparator. */
  let corpus = null;
  let corpusLoaded = false;
  try {
    corpus = JSON.parse(readFileSync(join(repoRoot, "crates/editor-bevy/play_script_corpus.json"), "utf8"));
    corpusLoaded = true;
  } catch { corpusLoaded = false; }
  const eqJson = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const avanceInicialOk = eqJson(parseEntrada("# avance inicial\nL R\n"), ["L", "R"])
    && eqJson(parseEntrada("L R # avance inicial RJ\nJ\n"), ["L", "R", "J"]);
  const corpusTokensOk = corpusLoaded && corpus.tokens.every((e) =>
    GRAMMAR.has(e.token) && eqJson(parseEntrada(e.token.toLowerCase()), [e.token])
    && (e.kind !== "restart" || e.token === "RESTART"));
  const corpusExpansionsOk = corpusLoaded && corpus.expansions.every((e) => {
    const rules = declaredRules({ simulation_rules_version: e.version });
    return !rules.error && rules.steps_per_token === e.steps_per_token;
  });
  const corpusScriptsOk = corpusLoaded && corpus.scripts.every((s) => eqJson(parseEntrada(s.text), s.expected));
  const neg = corpus?.negatives ?? {};
  const corpusNegativesOk = corpusLoaded
    && eqJson(parseEntrada(neg.unknown_token.script).filter((t) => !GRAMMAR.has(t)), [neg.unknown_token.token])
    && String(declaredRules({ simulation_rules_version: neg.unknown_version.version }).error ?? "").includes(neg.unknown_version.version);
  const ok = eqOk && divOk && resOk && notRunOk
    && corpusLoaded && avanceInicialOk && corpusTokensOk && corpusExpansionsOk && corpusScriptsOk && corpusNegativesOk;
  return {
    status: ok ? "PASS" : "FAIL",
    detail: { identical_traces_no_divergence: eqOk, first_divergence_player_at_token2: divOk, result_divergence_field: resOk, not_run_route_excluded_without_inheriting: notRunOk, corpus_693_loaded: corpusLoaded, comentario_avance_inicial_sin_ordenes: avanceInicialOk, corpus_693_tokens_y_alias: corpusTokensOk, corpus_693_pasos_por_version: corpusExpansionsOk, corpus_693_guiones_comentarios_comas_restart: corpusScriptsOk, corpus_693_negativos_token_version_desconocida: corpusNegativesOk, divergence_found: div },
  };
}

/* ---------- setup ---------- */
const catalog = JSON.parse(readFileSync(join(GRAVEDAD, "campana.json"), "utf8"));
const catalogById = Object.fromEntries(catalog.levels.map((l) => [l.id, l]));
let selected;
if (has("--all")) selected = catalog.levels.map((l) => l.id);
else if (args.includes("--levels")) selected = opt("--levels", "").split(",").map((s) => s.trim()).filter(Boolean);
else selected = [opt("--level", "nivel-3")];
for (const id of selected) {
  if (!catalogById[id]) { console.error(`comparar-rutas: nivel desconocido '${id}' (catálogo: ${Object.keys(catalogById).join(", ")})`); process.exit(2); }
}
const BIN = {
  play: process.env.PLAY_SCENE_BIN ?? join(repoRoot, "target/debug/play-scene"),
  player: process.env.PLAY_WINDOW_BIN ?? join(repoRoot, "target/debug/play-window"),
  ejecutor_rust_cli: process.env.PLAYER_RELEASE_BIN ?? join(repoRoot, "target/release/play-window"),
  playtest_cli: join(repoRoot, "target/debug/editor-playtest-cli"),
};
const ev = {
  tool: "scripts/comparar-nivel3-rutas.mjs", task: "TASK-667 (R24-15a)",
  started_at: startedAt, git_head: null, project: GRAVEDAD,
  binaries: {}, levels_selected: selected, levels: {}, surfaces_annex: {},
  self_test: selfTest(), acceptance: {}, first_failure: null, duration_ms: null,
};
if (has("--self-test")) {
  console.log(JSON.stringify(ev.self_test, null, 2));
  process.exit(ev.self_test.status === "PASS" ? 0 : 1);
}
{
  const g = run("git", ["rev-parse", "--short", "HEAD"]);
  ev.git_head = g.exit === 0 ? g.stdout.trim() : "unknown";
  const dirty = run("git", ["status", "--porcelain", "--", "crates", "scripts", "examples/lumi/campana/gravedad/project"]);
  ev.dirty_lines = dirty.stdout.trim() ? dirty.stdout.trim().split("\n").length : 0;
}
function failAt(where, detail) {
  if (!ev.first_failure) ev.first_failure = { where, detail };
  console.log(`comparar-rutas FAIL ${where}: ${detail}`);
}

/* ---------- build (fresh binaries from the current tree) ---------- */
ev.build = [];
if (!has("--skip-build")) {
  const tool = run("sh", ["-c", "command -v bld"]);
  const prefix = tool.exit === 0 && tool.stdout.trim() ? ["bld", "rust"] : [];
  const builds = [
    { name: "dev", cargs: ["cargo", "build", "-p", "editor-bevy", "--bin", "play-scene", "--bin", "play-window", "--bin", "editor-playtest-cli"], timeoutMs: 900_000 },
    { name: "release-player", cargs: ["cargo", "build", "--release", "-p", "editor-bevy", "--bin", "play-window"], timeoutMs: 1_200_000 },
  ];
  for (const b of builds) {
    const cmd = [...prefix, ...b.cargs];
    const r = run(cmd[0], cmd.slice(1), { timeoutMs: b.timeoutMs });
    ev.build.push({ name: b.name, command: cmd.join(" "), exit: r.exit, ms: r.ms, stderr_tail: r.stderr.trim().slice(-300) || null });
    console.log(`comparar-rutas build ${b.name}: exit=${r.exit} (${r.ms} ms)`);
    if (r.exit !== 0) failAt(`build:${b.name}`, `exit=${r.exit} :: ${cmd.join(" ")}`);
  }
} else {
  console.log("comparar-rutas: --skip-build (binarios existentes en target/)");
}
for (const [name, p] of Object.entries(BIN)) {
  ev.binaries[name] = { path: p, exists: existsSync(p), sha256: existsSync(p) ? sha256File(p) : null };
}

/* ---------- per-level contrast ---------- */
const ROUTE_ARGS = {
  play: (scene, script) => ["--scene", scene, "--script", script, "--trace"],
  player: (scene, script) => ["--headless", "--scene", scene, "--script", script, "--trace"],
  ejecutor_rust_cli: (scene, script) => ["--headless", "--scene", scene, "--script", script, "--trace"],
};
const MAIN_ROUTES = ["play", "player", "ejecutor_rust_cli"];
for (const id of selected) {
  const scenePath = join(GRAVEDAD, "scenes", `${id}.scene.json`);
  const scriptPath = join(GRAVEDAD, "scripts", `${id}.win.txt`);
  const sceneDoc = JSON.parse(readFileSync(scenePath, "utf8"));
  const rules = declaredRules(sceneDoc);
  const tokens = parseEntrada(readFileSync(scriptPath, "utf8"));
  const unknown = tokens.filter((t) => !GRAMMAR.has(t));
  const pickupCount = catalogById[id].parameters?.pickup_count ?? null;
  const L = {
    revision: {
      git_head: ev.git_head, dirty_lines: ev.dirty_lines,
      scene_sha256: sha256File(scenePath), script_sha256: sha256File(scriptPath),
      binaries: Object.fromEntries(MAIN_ROUTES.map((n) => [n, ev.binaries[n].sha256])),
    },
    reglas: rules,
    entrada: {
      tokens, token_count: tokens.length,
      tick_tokens: tokens.filter((t) => t !== "RESTART").length,
      expanded_steps_planned: rules.steps_per_token ? tokens.filter((t) => t !== "RESTART").length * rules.steps_per_token : null,
      unknown_tokens: unknown,
    },
    rutas: {}, divergencias: [], veredicto: null,
  };
  ev.levels[id] = L;
  if (rules.error || unknown.length) {
    failAt(id, `reglas/entrada inválida: ${rules.error ?? ""} desconocidos=${unknown.join(",")}`);
    for (const n of MAIN_ROUTES) L.rutas[n] = { status: "FAIL", cause: "nivel no ejecutable (reglas o tokens desconocidos)" };
    L.veredicto = "FAIL";
    continue;
  }
  const executed = [];
  for (const name of MAIN_ROUTES) {
    const bin = BIN[name];
    const rec = { status: "FAIL", exit: null, ms: null, result: null, primary: null, trace_sha256: null, rows: null, problems: null, cause: null };
    L.rutas[name] = rec;
    if (!existsSync(bin)) { rec.cause = `binario ausente en ${bin} (build previo falló o --skip-build sin compilar)`; failAt(`${id}:${name}`, rec.cause); continue; }
    const r = run(bin, ROUTE_ARGS[name](scenePath, scriptPath), { timeoutMs: 180_000 });
    rec.exit = r.exit; rec.ms = r.ms;
    const result = parseResult(r.stdout);
    const parsed = parseTraceLines(r.stdout);
    const { rows, problems } = buildRows(tokens, parsed, rules.steps_per_token);
    const pe = primaryEvidence(result, rows);
    rec.result = result ? `outcome=${result.outcome} score=${result.score} ticks=${result.ticks} player=${result.player}` : null;
    rec.result_fields = result ? { outcome: result.outcome, score: result.score, ticks: result.ticks, player: result.player } : null;
    rec.primary = pe;
    rec.rows = rows; rec.problems = problems;
    rec.trace_sha256 = sha256(parsed.map((p) => p.raw).join("\n"));
    rec.stderr_tail = r.stderr.trim().slice(-300) || null;
    const pair = scorePair(result?.score);
    const catalogOk = pickupCount === null || pair?.[1] === pickupCount;
    rec.status = r.exit === 0 && pe.victory_observed && catalogOk && problems.length === 0 ? "PASS" : "FAIL";
    if (rec.status !== "PASS") {
      rec.cause = `exit=${r.exit} victory=${pe.victory_observed} catalog_total=${catalogOk} problems=${problems.join(" | ") || "ninguno"} result=${rec.result}`;
      failAt(`${id}:${name}`, rec.cause);
    }
    executed.push({ name, rows, resultFields: rec.result_fields });
    console.log(`comparar-rutas ${id} ${name}: ${rec.status} ${rec.result ?? "(sin RESULT)"}`);
  }
  for (let i = 0; i < executed.length; i++) {
    for (let j = i + 1; j < executed.length; j++) {
      const a = executed[i], b = executed[j];
      const dRows = firstDivergenceRows(a.rows, b.rows);
      const dRes = dRows ? null : resultDivergence(a.resultFields, b.resultFields);
      if (dRows || dRes) {
        const d = { entre: [a.name, b.name], ...(dRows ?? { campo: `RESULT.${dRes.campo}`, a: dRes.a, b: dRes.b }), tick_token: dRows?.tick_token ?? null };
        L.divergencias.push(d);
        failAt(`${id}:divergencia`, `${a.name} vs ${b.name} primera diferencia campo=${d.campo} tick_token=${d.tick_token} indice=${d.indice ?? "RESULT"} a=${JSON.stringify(d.a)} b=${JSON.stringify(d.b)}`);
      }
    }
  }
  const allPass = MAIN_ROUTES.every((n) => L.rutas[n].status === "PASS");
  L.veredicto = allPass && L.divergencias.length === 0 ? "PASS" : "FAIL";
  console.log(`comparar-rutas ${id}: veredicto=${L.veredicto} divergencias=${L.divergencias.length}`);
}

/* ---------- annex surfaces: NOT_RUN without inheritance ---------- */
{
  const ptc = BIN.playtest_cli;
  let version = null, usage = null;
  if (existsSync(ptc)) {
    const v = run(ptc, ["--version"], { timeoutMs: 30_000 });
    version = { exit: v.exit, stdout: v.stdout.trim().slice(0, 120) };
    const u = run(ptc, ["verify"], { timeoutMs: 30_000 });
    usage = { exit: u.exit, stderr_first: (u.stderr || u.stdout).trim().split("\n")[0]?.slice(0, 200) ?? null };
  }
  ev.surfaces_annex.playtest_cli_replay = {
    status: "NOT_RUN",
    cause: "editor-playtest-cli verifica replay JSON (--replay) y carece de superficie de grabación desde scripts .win.txt; no existe replay grabado del nivel de la campaña de gravedad. La ruta no se ejecutó sobre el guion y no hereda el resultado de las rutas principales.",
    condition: "subcomando record (o runner replay) en editor-playtest-cli + replay de nivel-3 grabado desde el guion de TASK-643",
    probe: { binary: ptc, exists: existsSync(ptc), version, usage_without_replay: usage },
  };
  ev.surfaces_annex.ventana_player = {
    status: "NOT_RUN",
    cause: "play-window en ventana lee el teclado real: el contrato del producto rechaza --script/--inputs sin --headless (parse_cli: '--script/--inputs need --headless'); no hay superficie de inyección del guion en ventana en este entorno. Solo se acredita la ruta headless (player).",
    condition: "harness de teclado sintético con foco (wtype/ydotool) en sesión aislada, o superficie de inyección en modo ventana",
  };
  ev.surfaces_annex.humano = {
    status: "NOT_RUN",
    cause: "partida humana pendiente de la persona (TASK-638); la inyección sintética no la sustituye y se mantiene independiente del contraste de rutas.",
  };
}

/* ---------- verdicts per AC + evidence ---------- */
const n3 = ev.levels["nivel-3"];
const ac1Executed = selected.includes("nivel-3") && Boolean(n3);
const ac1 = !ac1Executed ? "NOT_RUN"
  : (n3.veredicto === "PASS" && scorePair(n3.rutas.play.result_fields?.score)?.[0] === 4) ? "PASS" : "FAIL";
/* AC2: divergence identification is exercised by the pairwise
 * compare over executed nivel-3 routes plus the embedded
 * self-test (which also proves a NOT_RUN route is excluded
 * without inheriting). Without nivel-3 executed, AC2 is NOT_RUN. */
const ac2 = ev.self_test.status === "FAIL" ? "FAIL" : (ac1Executed ? "PASS" : "NOT_RUN");
ev.acceptance = {
  AC1: ac1,
  AC1_detail: ac1Executed
    ? `nivel-3 ${n3.veredicto} · play=${n3.rutas.play.status} player=${n3.rutas.player.status} ejecutor_rust_cli=${n3.rutas.ejecutor_rust_cli.status} · victoria ${n3.rutas.play.result_fields?.score ?? "sin RESULT"} (catálogo pickup_count=${catalogById["nivel-3"].parameters?.pickup_count}) · mismo comparador por catálogo para los otros siete (ejecutar con --all; niveles seleccionados: ${selected.join(",")})`
    : `nivel-3 no seleccionado (seleccionados: ${selected.join(",")}); ejecutar sin --levels/--level excluyente`,
  AC2: ev.self_test.status === "FAIL" ? "FAIL" : ac2,
  AC2_detail: `self-test=${ev.self_test.status} · primera divergencia identificada por campo/tick en cada par ejecutado (nivel-3: ${n3?.divergencias.length ?? "no ejecutado"}) · rutas anexas NOT_RUN sin heredar: ${Object.keys(ev.surfaces_annex).join(", ")}`,
  por_ruta_nivel3: ac1Executed ? Object.fromEntries(MAIN_ROUTES.map((n) => [n, n3.rutas[n].status])) : {},
  otros_niveles: Object.fromEntries(Object.entries(ev.levels).filter(([k]) => k !== "nivel-3").map(([k, v]) => [k, v.veredicto])),
};
const anyFail = Object.values(ev.levels).some((l) => l.veredicto === "FAIL") || ac1 === "FAIL" || ev.acceptance.AC2 === "FAIL";
ev.verdict = anyFail ? "FAIL" : (ac1 === "PASS" && ev.acceptance.AC2 === "PASS" ? "PASS" : "PARTIAL");
ev.duration_ms = Date.now() - Date.parse(startedAt);
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(ev, null, 2) + "\n");
console.log(`comparar-rutas: verdict=${ev.verdict} AC1=${ev.acceptance.AC1} AC2=${ev.acceptance.AC2} self_test=${ev.self_test.status}`);
console.log(`comparar-rutas: evidencia ${OUT}`);
process.exit(anyFail ? 1 : 0);
