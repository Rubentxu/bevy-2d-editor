#!/usr/bin/env node
/**
 * comparar-nivel3-agentico.mjs — TASK-668 (R24-15b) agentic contrast,
 * adjusted for TASK-670 AC2 (declared 60 Hz expansion + physical tick_count).
 *
 * A transport proof does not accredit a match result (TASK-668):
 * this script consumes the SAME nivel-3 winning script (TASK-643,
 * committed beside campana.json) through the three agentic
 * interfaces with their CURRENT adapters, in validated batches,
 * and contrasts the per-token progress against the common pattern
 * acredited by TASK-667 (scripts/comparar-nivel3-rutas.mjs, route
 * `play`: revision, rules, entrada, tick_token/paso_fisico rows
 * and RESULT). Results are kept per route, never merged.
 *
 * Routes (reused as-is; no production behavior changed):
 *   mcp_stdio     editor-mcp-server stdio tools/call over the
 *                 shared RuntimeService (TASK-627/628):
 *                 runtime.launch -> runtime.batch chunks ->
 *                 runtime.close.
 *   webmcp_sidecar
 *                 The WebMCP host executor wire: the loopback
 *                 HTTP sidecar of editor-mcp-server
 *                 (POST /v1/runtime/dispatch, TASK-628/639),
 *                 driven over a real socket with a session
 *                 token — the same contract the browser
 *                 webmcp-runtime-host speaks (see
 *                 crates/editor-bevy/tests/runtime_sidecar628.rs).
 *                 A real Chrome/WebMCP host is NOT_RUN here
 *                 (TASK-628 already declared it); the socket
 *                 wire is what executes.
 *   code_mode_plan
 *                 editor-code-mode --plan (TASK-625 data-plan
 *                 lane, no provider/sandbox/Node): launch ->
 *                 batch chunks -> close as plan steps with
 *                 `$launch.session_id` refs, tools named
 *                 explicitly via --allow-tool.
 *
 * Feeding (one intention, batches): each 100 ms script token
 * is expanded by the caller exactly like play-scene
 * (SimulationRulesVersion::expand_token, TASK-633/670): the
 * first physics step carries the token (single jump edge),
 * the remaining steps carry the held directions with jump
 * released. Every physics step is a runtime.step subop with
 * ticks:1 inside a validated runtime.batch, and every token
 * ends with a runtime.inspect snapshot row (tick_count is
 * the PHYSICAL count: 6, 12, ... at 60 Hz). Batch caps
 * respected: <=100 ops per batch, <=10000 cumulative ticks;
 * validated in Rust before execution. Feeding stops at the
 * first terminal physics step (play-scene semantics): the
 * interactive routes (MCP stdio, WebMCP sidecar) observe the
 * outcome after each 1-tick batch and stop online; the
 * service itself ticks unconditionally (runtime_step and the
 * batch loop never break on a terminal outcome, and the
 * outcome never freezes movement), so a chunk fed blind
 * would overshoot the win step and move the player past the
 * pattern position. Code Mode plans are static (no
 * conditional steps), so that route runs a discarded probe
 * plan over the full expansion, reads the first terminal
 * tick_count from the probe's own step snapshots, and runs
 * the accredited plan truncated at exactly that step
 * (disclosed in the evidence; the probe never accredits).
 *
 * TASK-678 (R25-08): intermediate physical steps consume
 * summary snapshots (summary:true on runtime.step and
 * runtime.inspect, TASK-654): substeps inside a token and
 * non-terminal tokens never recompute the full-tape hash;
 * only the terminal receipt and the route final snapshot
 * are taken full (closing fingerprints, excluded from the
 * avoided-visits count). Summary snapshots carry the same
 * row data (position, score, outcome, tick_count), so the
 * result and first divergence vs the pattern are
 * unchanged. Per route, hash_visits records summary/full/
 * closing calls, entries actually visited and entries
 * avoided (a summary snapshot at tick_count k avoids the
 * k entries a full snapshot would have walked; for the
 * interactive routes, n consecutive steps requested full
 * in both calls = n(n+1) entries).
 *
 * Declared rules (TASK-670 AC1, commit 1cdfa08): nivel-3
 * declares sim-rules-v2-60hz (tick 1/60 s, token = 6 steps)
 * and runtime.launch now honours the declaration: the
 * launch snapshot reports tick_dt_secs ~= 1/60,
 * simulation_rules_version and steps_per_token, recorded
 * per route as reglas_host. Token expansion stays with
 * this caller, as in play-scene.
 *
 * Verdicts per route: PASS only with primary executed evidence
 * (complete per-token trace, final outcome win, full score)
 * AND complete parity vs the pattern (TASK-673): every row must
 * carry comparable token, score, outcome, physical step (route
 * tick_count vs pattern paso_fisico) and finite player position,
 * with the position inside PLAYER_TOL. Local victory (trace +
 * win + full score, route-only) is reported separately from
 * parity: parity "incomplete" means a required field is absent
 * or not comparable (there are no differing values to name);
 * parity "divergent" names the first differing field/index.
 * Both block PASS and victory accreditation; only divergence
 * is a mismatch. Executed without local victory is FAIL.
 * Never executed (binary or host unavailable, transport
 * refused) is NOT_RUN with cause + condition and victory never
 * accredited: a summary without a trace proves nothing about
 * tick equality.
 *
 * Usage:
 *   node scripts/comparar-nivel3-agentico.mjs [--skip-build]
 *        [--skip-667] [--pattern <667-evidence.json>]
 *        [--out <evidence.json>] [--self-test]
 * Binaries are REBUILT from the current tree first (bld rust
 * cargo build; --skip-build reuses target/ but records hashes).
 * The 667 contrast is re-run (unless --skip-667 reuses its
 * evidence JSON) so nivel-3 PASS on play/player/ejecutor_rust_cli
 * is re-verified on this revision before serving as pattern.
 * Exit 0 = no FAIL among executed legs; 1 = FAIL; 2 = usage.
 * Evidence JSON always written (default:
 * target/comparar-agentico-668.json). The generated Code Mode
 * plan is kept beside it (target/code-mode-plan-668.json).
 */
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, writeFileSync } from "node:fs";
import { request as httpRequest } from "node:http";
import { createServer } from "node:net";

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
const OUT = resolve(opt("--out", join(repoRoot, "target/comparar-agentico-668.json")));
const PLAN_PATH = join(repoRoot, "target/code-mode-plan-668.json");
const PROBE_PLAN_PATH = join(repoRoot, "target/code-mode-plan-668.probe.json");
const PATTERN_667 = resolve(opt("--pattern", join(repoRoot, "target/comparar-rutas-667.json")));
const startedAt = new Date().toISOString();
const sha256 = (buf) => createHash("sha256").update(buf).digest("hex");
const sha256File = (p) => sha256(readFileSync(p));
function runSync(cmd, cmdArgs, opts = {}) {
  const t0 = Date.now();
  const r = spawnSync(cmd, cmdArgs, {
    encoding: "utf8",
    timeout: opts.timeoutMs ?? 180_000,
    env: opts.env ?? process.env,
    cwd: opts.cwd ?? repoRoot,
    maxBuffer: 128 * 1024 * 1024,
  });
  return {
    exit: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "",
    ms: Date.now() - t0,
    error: r.error ? String(r.error.message ?? r.error) : null,
  };
}
const delay = (ms) => new Promise((res) => setTimeout(res, ms));

/* ---------- shared grammar (mirror of play_script.rs, TASK-659;
 * comment semantics TASK-685: per line, the first '#' starts a
 * comment running to end-of-line — trailing comments after
 * tokens and '#' glued to a token both cut there; no valid
 * token contains '#', so no quoting/escaping is needed. The
 * single expansion corpus shared with Rust is
 * crates/editor-bevy/play_script_corpus.json; --self-test pins
 * this mirror to it.) ---------- */
const TOKEN_INPUT = {
  L: { left: true }, LEFT: { left: true },
  R: { right: true }, RIGHT: { right: true },
  J: { jump: true }, JUMP: { jump: true },
  RJ: { right: true, jump: true }, LJ: { left: true, jump: true },
  ".": {}, "-": {}, NONE: {},
};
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
const PLAYER_TOL = 1.0; // world units: cross-tick-rate physical divergence
const parsePlayerStr = (s) => {
  const m = String(s ?? "").match(/^\((-?[\d.]+),(-?[\d.]+)\)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
};

/* ---------- rows, victory, first divergence (vs 667 pattern) ---------- */
const isTerminalOutcome = (o) => o != null && o !== "playing";
function snapshotRow(token, idx, snap, stepsPerToken) {
  const focus = snap?.focus_entity ?? "Player";
  const ent = (snap?.entities ?? []).find((e) => e.name === focus);
  const tr = ent?.translation;
  const tickToken = idx + 1;
  const outcome = snap?.match_outcome ?? null;
  const tickCount = snap?.tick_count ?? null;
  return {
    tick_token: tickToken, token,
    player: Array.isArray(tr) ? [tr[0], tr[1]] : null,
    score: `${snap?.score ?? "?"}/${snap?.total_pickups ?? "?"}`,
    outcome,
    tick_count: tickCount,
    paso_fisico: isTerminalOutcome(outcome)
      ? { exacto: false, min: (tickToken - 1) * stepsPerToken + 1, max: tickToken * stepsPerToken }
      : { exacto: true, valor: tickCount },
  };
}
/* Primary evidence only: a final summary without a complete
 * per-token trace never accredits victory. tick_count is the
 * PHYSICAL physics-step count (TASK-670): a non-terminal row
 * must sit exactly at tick_token * steps_per_token; the
 * terminal row (last only) may land inside its token's
 * interval [(tick_token-1)*steps+1 .. tick_token*steps],
 * because feeding stops at the first terminal step. A
 * trace is complete when it covers every token, or stops
 * at a terminal row (later tokens are never fed, mirroring
 * play-scene). Unexpanded feeding (1 tick/token) can never
 * be complete under a 6-steps-per-token declaration. */
function victoryCheck(rows, tokenCount, pickupCount, stepsPerToken) {
  let sequential = rows.length > 0;
  let physicalOk = true;
  rows.forEach((r, i) => {
    const tk = i + 1;
    if (r.tick_token !== tk) sequential = false;
    const terminal = isTerminalOutcome(r.outcome);
    if (terminal && i !== rows.length - 1) sequential = false;
    if (terminal) {
      if (!(r.tick_count >= (tk - 1) * stepsPerToken + 1 && r.tick_count <= tk * stepsPerToken)) physicalOk = false;
    } else if (r.tick_count !== tk * stepsPerToken) physicalOk = false;
  });
  const last = rows.at(-1);
  const covered = rows.length === tokenCount || isTerminalOutcome(last?.outcome);
  const complete = sequential && physicalOk && covered;
  const full = last?.score === `${pickupCount}/${pickupCount}`;
  return {
    trace_complete: complete,
    trace_rows: rows.length,
    final_outcome: last?.outcome ?? null,
    final_score: last?.score ?? null,
    victory_observed: Boolean(complete && last?.outcome === "win" && full),
  };
}
/* Parity vs the 667 pattern rows (play route), separate from
 * local victory (victoryCheck). Every row must be comparable:
 * token, tick_token, score, outcome, physical step (route
 * tick_count vs pattern paso_fisico) and a finite player
 * position on both sides. estado:
 *   complete   — every field comparable and equal (player
 *                within PLAYER_TOL);
 *   incomplete — a required field is absent/non-finite/not
 *                comparable on either side (first: campo,
 *                indice, patron/ruta values, motivo);
 *   divergent  — comparable values differ (first names campo,
 *                indice, tick_token and both values).
 * Field order per row: token, tick_token, score, outcome,
 * tick_count, player. */
const isFiniteNum = (v) => typeof v === "number" && Number.isFinite(v);
function parityCheck(patternRows, routeRows) {
  const n = Math.max(patternRows.length, routeRows.length);
  for (let i = 0; i < n; i++) {
    const p = patternRows[i], r = routeRows[i];
    if (!p || !r) return { estado: "divergent", first: { tick_token: (p ?? r).tick_token ?? i + 1, indice: i, campo: "filas", patron: p ?? null, ruta: r ?? null } };
    const at = (obj) => ({ tick_token: r.tick_token ?? p.tick_token ?? i + 1, indice: i, ...obj });
    const incomplete = (obj) => ({ estado: "incomplete", first: at(obj) });
    const divergent = (obj) => ({ estado: "divergent", first: at(obj) });
    if (r.token == null || p.token == null) return incomplete({ campo: "token", patron: p.token ?? null, ruta: r.token ?? null, motivo: "token ausente en patrón o ruta" });
    if (r.token !== p.token) return divergent({ campo: "token", patron: p.token, ruta: r.token });
    if (r.tick_token == null || p.tick_token == null) return incomplete({ campo: "tick_token", patron: p.tick_token ?? null, ruta: r.tick_token ?? null, motivo: "tick_token ausente en patrón o ruta" });
    if (r.tick_token !== p.tick_token) return divergent({ campo: "tick_token", patron: p.tick_token, ruta: r.tick_token });
    if (r.score == null || p.score == null) return incomplete({ campo: "score", patron: p.score ?? null, ruta: r.score ?? null, motivo: "score ausente en patrón o ruta" });
    if (r.score !== p.score) return divergent({ campo: "score", patron: p.score, ruta: r.score });
    if (r.outcome == null || p.outcome == null) return incomplete({ campo: "outcome", patron: p.outcome ?? null, ruta: r.outcome ?? null, motivo: "outcome ausente en patrón o ruta" });
    if (r.outcome !== p.outcome) return divergent({ campo: "outcome", patron: p.outcome, ruta: r.outcome });
    const pf = p.paso_fisico;
    const pfOk = pf != null && (pf.exacto ? isFiniteNum(pf.valor) : isFiniteNum(pf.min) && isFiniteNum(pf.max));
    if (!pfOk || !isFiniteNum(r.tick_count)) return incomplete({ campo: "tick_count", patron: pf ?? null, ruta: r.tick_count ?? null, motivo: !isFiniteNum(r.tick_count) ? "tick_count de ruta ausente o no finito" : "paso_fisico del patrón ausente o no comparable" });
    const tickOk = pf.exacto ? r.tick_count === pf.valor : (r.tick_count >= pf.min && r.tick_count <= pf.max);
    if (!tickOk) return divergent({ campo: "tick_count", patron: pf, ruta: r.tick_count });
    const pp = parsePlayerStr(p.player);
    const rp = Array.isArray(r.player) && r.player.length === 2 && r.player.every(isFiniteNum) ? r.player : null;
    if (!pp || !rp) return incomplete({ campo: "player", patron: p.player ?? null, ruta: r.player ?? null, motivo: !rp ? "posición de ruta ausente o no finita" : "posición del patrón no comparable" });
    if (Math.abs(rp[0] - pp[0]) > PLAYER_TOL || Math.abs(rp[1] - pp[1]) > PLAYER_TOL) return divergent({ campo: "player", patron: p.player, ruta: r.player });
  }
  return { estado: "complete", first: null };
}

/* ---------- self-test of AC1/AC2 logic (same functions as runs) ---------- */
function selfTest() {
  const S = 6;
  const P = [
    { tick_token: 1, token: ".", player: "(0,0)", score: "0/4", outcome: "playing", paso_fisico: { exacto: true, valor: 6 } },
    { tick_token: 2, token: "R", player: "(20,0)", score: "1/4", outcome: "playing", paso_fisico: { exacto: true, valor: 12 } },
    { tick_token: 3, token: "RJ", player: "(30,50)", score: "4/4", outcome: "win", paso_fisico: { exacto: false, min: 13, max: 18 } },
  ];
  /* Physical tick_count: 6, 12, and 17 (terminal step inside token 3). */
  const eqRows = P.map((p) => ({ tick_token: p.tick_token, token: p.token, player: parsePlayerStr(p.player), score: p.score, outcome: p.outcome, tick_count: [6, 12, 17][p.tick_token - 1] }));
  const eqParity = parityCheck(P, eqRows);
  const eqOk = eqParity.estado === "complete" && eqParity.first === null && victoryCheck(eqRows, 3, 4, S).victory_observed;
  const divRows = structuredClone(eqRows); divRows[1].score = "0/4";
  const divParity = parityCheck(P, divRows);
  const div = divParity.first;
  const divOk = divParity.estado === "divergent" && div?.campo === "score" && div?.tick_token === 2 && div?.indice === 1;
  /* TASK-673: local victory is separate from pattern parity.
   * A missing position leaves parity INCOMPLETE (not silently
   * equal, not a value mismatch) and blocks accreditation,
   * even though the local win/score trace still holds. */
  const missingPlayer = structuredClone(eqRows); missingPlayer[1].player = null;
  const mp = parityCheck(P, missingPlayer);
  const missingPlayerOk = mp.estado === "incomplete" && mp.first?.campo === "player" && mp.first?.tick_token === 2 && mp.first?.indice === 1
    && victoryCheck(missingPlayer, 3, 4, S).victory_observed === true;
  const nonFinite = structuredClone(eqRows); nonFinite[1].player = [Number.NaN, 0];
  const nf = parityCheck(P, nonFinite);
  const nonFiniteOk = nf.estado === "incomplete" && nf.first?.campo === "player" && nf.first?.tick_token === 2;
  /* A changed token is a divergence naming its index; a
   * missing token is incomplete parity. */
  const tokenChanged = structuredClone(eqRows); tokenChanged[1].token = "L";
  const tc = parityCheck(P, tokenChanged);
  const tokenOk = tc.estado === "divergent" && tc.first?.campo === "token" && tc.first?.tick_token === 2 && tc.first?.indice === 1 && tc.first?.patron === "R" && tc.first?.ruta === "L";
  const tokenMissing = structuredClone(eqRows); tokenMissing[0].token = null;
  const tm = parityCheck(P, tokenMissing);
  const tokenMissingOk = tm.estado === "incomplete" && tm.first?.campo === "token" && tm.first?.tick_token === 1;
  const tickMissing = structuredClone(eqRows); tickMissing[1].tick_count = null;
  const tk = parityCheck(P, tickMissing);
  const tickMissingOk = tk.estado === "incomplete" && tk.first?.campo === "tick_count" && tk.first?.tick_token === 2;
  /* PLAYER_TOL preserved: inside tolerance is parity-complete,
   * outside is a player divergence. */
  const withinTol = structuredClone(eqRows); withinTol[1].player = [20.5, 0];
  const withinOk = parityCheck(P, withinTol).estado === "complete";
  const outsideTol = structuredClone(eqRows); outsideTol[1].player = [22, 0];
  const ot = parityCheck(P, outsideTol);
  const outsideOk = ot.estado === "divergent" && ot.first?.campo === "player" && ot.first?.tick_token === 2;
  /* Summary without trace: final row claims win but the trace
   * is truncated — victory must NOT be accredited. */
  const truncated = eqRows.slice(0, 2);
  const truncOk = !victoryCheck(truncated, 3, 4, S).victory_observed && victoryCheck(truncated, 3, 4, S).trace_complete === false;
  /* Executed without victory: complete trace, outcome playing.
   * Playing at token 3 must sit exactly at tick 18. */
  const noWin = structuredClone(eqRows); noWin[2].outcome = "playing"; noWin[2].score = "3/4"; noWin[2].tick_count = 18;
  const noWinOk = !victoryCheck(noWin, 3, 4, S).victory_observed && victoryCheck(noWin, 3, 4, S).trace_complete;
  /* TASK-668 feeding (1 tick/token) under a 6-step declaration
   * is never a complete physical trace. */
  const unexpanded = eqRows.map((r) => ({ ...r, tick_count: r.tick_token }));
  const unexpOk = victoryCheck(unexpanded, 3, 4, S).trace_complete === false && !victoryCheck(unexpanded, 3, 4, S).victory_observed;
  const expanded = expandTokenInputs("RJ", S);
  const expOk = expanded.length === S && expanded[0].jump === true && expanded.slice(1).every((i) => i.jump === false && i.right === true);
  /* TASK-678 (R25-08): a summary snapshot carries the same
   * row data as a full one (only the fingerprint fields
   * differ), so result and first divergence vs the pattern
   * are unchanged; intermediate ops request summary while
   * the terminal step/inspect stay full; the avoided-visits
   * counter sums tick_count per summary snapshot (n steps
   * in two calls = n(n+1)) and closing fulls stay out. */
  const fullSnapA = { tick_count: 12, match_outcome: "playing", score: 1, total_pickups: 4, focus_entity: "Player", entities: [{ name: "Player", translation: [20, 0] }], inputs_hash: "abc", inputs_hash_verified: true, inputs_hash_entries_visited: 12 };
  const summarySnapA = { ...fullSnapA, inputs_hash: null, inputs_hash_verified: false, inputs_hash_entries_visited: 0 };
  const rowEqOk = JSON.stringify(snapshotRow("R", 1, summarySnapA, S)) === JSON.stringify(snapshotRow("R", 1, fullSnapA, S))
    && parityCheck(P, [eqRows[0], snapshotRow("R", 1, summarySnapA, S), eqRows[2]]).estado === "complete";
  const counterT = newHashVisitCounter();
  for (let k = 1; k <= 3; k++) {
    accountSummaryVisit(counterT, { tick_count: k, inputs_hash_entries_visited: 0 });
    accountSummaryVisit(counterT, { tick_count: k, inputs_hash_entries_visited: 0 });
  }
  accountFullVisit(counterT, { inputs_hash_entries_visited: 3 }, true);
  const counterOk = counterT.resumen.llamadas === 6 && counterT.resumen.entradas_visitadas === 0
    && counterT.resumen.entradas_evitadas === 12 && counterT.cierre.entradas_visitadas === 3 && counterT.anomalias === 0;
  const stepSummaryOp = tokenStepOp({ right: true }, true);
  const stepFullOp = tokenStepOp({ right: true });
  const planStepsT = codeModePlanSteps("scenes/x.json", [[{ right: true }, { right: true }], [{ right: true }]], {
    stepSummary: (tokenIdx, subIdx) => !(tokenIdx === 1 && subIdx === 0),
    inspectSummary: (tokenIdx) => tokenIdx < 1,
  });
  const planOpsT = planStepsT.filter((s) => s.tool === "runtime.batch").flatMap((s) => s.args.ops);
  const planSummaryOk = stepSummaryOp.params.summary === true && !("summary" in stepFullOp.params)
    && planOpsT[0].params.summary === true && planOpsT[1].params.summary === true
    && planOpsT[2].params.summary === true
    && !("summary" in planOpsT[3].params) && !("summary" in planOpsT[4].params);
  /* TASK-685 (R25-15): single expansion corpus shared with Rust
   * (crates/editor-bevy/play_script_corpus.json; source of truth
   * play_script.rs + SimulationRulesVersion::expand_token, pinned
   * by the Rust unit tests). This mirror must reproduce every
   * token/alias, every expansion vector, every script case
   * (comments to end-of-line, commas, RESTART, CRLF) and both
   * negatives (unknown token, unknown rules version). */
  let corpus = null;
  let corpusLoaded = false;
  try {
    corpus = JSON.parse(readFileSync(join(repoRoot, "crates/editor-bevy/play_script_corpus.json"), "utf8"));
    corpusLoaded = true;
  } catch { corpusLoaded = false; }
  const normInput = (i) => ({ left: !!i?.left, right: !!i?.right, jump: !!i?.jump });
  const eqJson = (a, b) => JSON.stringify(a) === JSON.stringify(b);
  const avanceInicialOk = eqJson(parseEntrada("# avance inicial\nL R\n"), ["L", "R"])
    && eqJson(parseEntrada("L R # avance inicial RJ\nJ\n"), ["L", "R", "J"]);
  const corpusTokensOk = corpusLoaded && corpus.tokens.every((e) => {
    if (e.kind === "restart") return e.token === "RESTART" && !("RESTART" in TOKEN_INPUT);
    return eqJson(normInput(TOKEN_INPUT[e.token]), e.input);
  });
  const corpusExpansionsOk = corpusLoaded && corpus.expansions.every((e) => {
    const rules = declaredRules({ simulation_rules_version: e.version });
    return !rules.error && rules.steps_per_token === e.steps_per_token
      && eqJson(expandTokenInputs(e.token, e.steps_per_token).map(normInput), e.steps);
  });
  const corpusScriptsOk = corpusLoaded && corpus.scripts.every((s) => eqJson(parseEntrada(s.text), s.expected));
  const neg = corpus?.negatives ?? {};
  const corpusNegativesOk = corpusLoaded
    && eqJson(parseEntrada(neg.unknown_token.script).filter((t) => !(t in TOKEN_INPUT) && t !== "RESTART"), [neg.unknown_token.token])
    && String(declaredRules({ simulation_rules_version: neg.unknown_version.version }).error ?? "").includes(neg.unknown_version.version);
  const ok = eqOk && divOk && truncOk && noWinOk && unexpOk && expOk
    && missingPlayerOk && nonFiniteOk && tokenOk && tokenMissingOk && tickMissingOk && withinOk && outsideOk
    && rowEqOk && counterOk && planSummaryOk
    && corpusLoaded && avanceInicialOk && corpusTokensOk && corpusExpansionsOk && corpusScriptsOk && corpusNegativesOk;
  return {
    status: ok ? "PASS" : "FAIL",
    detail: {
      identical_trace_no_divergence_and_victory: eqOk,
      first_divergence_score_at_token2: divOk,
      summary_without_trace_never_accredits_victory: truncOk,
      complete_trace_without_win_not_victory: noWinOk,
      unexpanded_1tick_per_token_never_complete: unexpOk,
      expand_token_single_jump_edge_first_step_only: expOk,
      missing_position_parity_incomplete_local_victory_kept: missingPlayerOk,
      nonfinite_position_parity_incomplete: nonFiniteOk,
      changed_token_divergent_names_index: tokenOk,
      missing_token_parity_incomplete: tokenMissingOk,
      missing_tick_count_parity_incomplete: tickMissingOk,
      position_within_tolerance_parity_complete: withinOk,
      position_outside_tolerance_player_divergence: outsideOk,
      summary_snapshot_row_matches_full: rowEqOk,
      hash_counter_avoids_nplus1_and_excludes_closing: counterOk,
      intermediate_ops_summary_terminal_ops_full: planSummaryOk,
      corpus_685_loaded: corpusLoaded,
      comentario_avance_inicial_sin_ordenes: avanceInicialOk,
      corpus_685_tokens_y_alias: corpusTokensOk,
      corpus_685_expansiones_rust: corpusExpansionsOk,
      corpus_685_guiones_comentarios_comas_restart: corpusScriptsOk,
      corpus_685_negativos_token_version_desconocida: corpusNegativesOk,
      divergence_found: div,
    },
  };
}

/* ---------- batch feeding shared by the three routes ---------- */
const MAX_BATCH_OPS = 100; // runtime_service.rs MAX_BATCH_OPS (TASK-628)
/* Mirror of SimulationRulesVersion::expand_token: first step
 * carries the token (single jump edge), later steps hold the
 * directions with jump released. */
function expandTokenInputs(token, stepsPerToken) {
  const base = TOKEN_INPUT[token];
  const inputs = [];
  for (let i = 0; i < stepsPerToken; i++) {
    inputs.push(i === 0
      ? { left: !!base.left, right: !!base.right, jump: !!base.jump }
      : { left: !!base.left, right: !!base.right, jump: false });
  }
  return inputs;
}
/* TASK-678 (R25-08): inputs_hash entry-visit accounting.
 * A summary snapshot reports inputs_hash_entries_visited=0
 * and its tick_count entries are the ones a full snapshot
 * would have walked (avoided). Full snapshots taken as
 * closing receipts (terminal token / final snapshot) are
 * bucketed apart so they stay out of the avoided count. */
function newHashVisitCounter() {
  return {
    pasos_fisicos: 0,
    resumen: { llamadas: 0, entradas_visitadas: 0, entradas_evitadas: 0 },
    completo: { llamadas: 0, entradas_visitadas: 0 },
    cierre: { llamadas: 0, entradas_visitadas: 0 },
    anomalias: 0,
  };
}
function visitedEntries(snap) {
  const v = snap?.inputs_hash_entries_visited;
  return Number.isFinite(v) ? v : null;
}
function accountSummaryVisit(counter, snap) {
  const visited = visitedEntries(snap);
  const tickCount = snap?.tick_count;
  counter.resumen.llamadas += 1;
  if (visited === null || visited !== 0 || !Number.isFinite(tickCount)) counter.anomalias += 1;
  if (visited !== null) counter.resumen.entradas_visitadas += visited;
  if (visited === 0 && Number.isFinite(tickCount)) counter.resumen.entradas_evitadas += tickCount;
}
function accountFullVisit(counter, snap, cierre) {
  const visited = visitedEntries(snap);
  const bucket = cierre ? counter.cierre : counter.completo;
  bucket.llamadas += 1;
  if (visited === null) counter.anomalias += 1;
  else bucket.entradas_visitadas += visited;
}
function hashVisitSnapshot(counter, evitadasEsperadas) {
  return { ...structuredClone(counter), evitadas_esperadas: evitadasEsperadas ?? null };
}
function tokenBatchOps(inputs, { summaryStep, summaryInspect }) {
  const ops = inputs.map((input, i) => tokenStepOp(input, summaryStep(i)));
  ops.push({ method: "runtime.inspect", params: summaryInspect ? { summary: true } : {} });
  return ops;
}
/* Rows from Code Mode batch results: inspect records in
 * feeding order, one per fed token. */
function rowsFromBatchResults(batchResults, tokens, stepsPerToken) {
  const rows = [];
  for (const b of batchResults) {
    for (const rec of b?.results ?? []) {
      if (rec.method === "runtime.inspect" && rec.ok && rows.length < tokens.length) {
        const idx = rows.length;
        rows.push(snapshotRow(tokens[idx], idx, rec.result, stepsPerToken));
      }
    }
  }
  return rows;
}
function batchRecord(b) {
  return { ops_requested: b?.ops_requested ?? null, ops_executed: b?.ops_executed ?? null, cost: b?.cost ?? null, error: b?.error ?? null, cancelled: b?.cancelled ?? null };
}
/* Interactive feeding (MCP stdio, WebMCP sidecar): one
 * validated runtime.batch per physics step ([step, inspect]),
 * observing the outcome after every step so feeding stops
 * at the first terminal step and never overshoots it.
 * TASK-678 (R25-08): every feeding step/inspect pair is
 * requested summary (summary:true); the outcome, tick and
 * row data are read from the summary snapshot online, so
 * the stop at the first terminal step stays immediate. On
 * that terminal step only, one full inspect is taken as
 * the closing terminal receipt (closing fingerprint,
 * outside the avoided-visits count) and feeding stops. */
async function feedExpandedInteractive(dispatchBatch, tokens, stepsPerToken) {
  const rows = [];
  const batches = [];
  const hashCounter = newHashVisitCounter();
  let stoppedAtTerminal = false;
  let feedError = null;
  outer:
  for (let idx = 0; idx < tokens.length; idx++) {
    let lastSnap = null;
    for (const input of expandTokenInputs(tokens[idx], stepsPerToken)) {
      const b = await dispatchBatch([tokenStepOp(input, true), { method: "runtime.inspect", params: { summary: true } }]);
      batches.push(batchRecord(b));
      const stepRec = (b?.results ?? []).find((r) => r.method === "runtime.step" && r.ok);
      accountSummaryVisit(hashCounter, stepRec?.result?.snapshot);
      const insp = (b?.results ?? []).find((r) => r.method === "runtime.inspect" && r.ok);
      if (!insp) { feedError = `sin inspect ok en token ${idx + 1}`; break outer; }
      accountSummaryVisit(hashCounter, insp.result);
      hashCounter.pasos_fisicos += 1;
      lastSnap = insp.result;
      if (isTerminalOutcome(lastSnap?.match_outcome)) {
        stoppedAtTerminal = true;
        const cierreBatch = await dispatchBatch([{ method: "runtime.inspect", params: {} }]);
        batches.push(batchRecord(cierreBatch));
        const cierreInsp = (cierreBatch?.results ?? []).find((r) => r.method === "runtime.inspect" && r.ok);
        if (!cierreInsp) { feedError = `sin inspect completo de cierre en token ${idx + 1}`; break outer; }
        accountFullVisit(hashCounter, cierreInsp.result, true);
        lastSnap = cierreInsp.result;
        break;
      }
    }
    rows.push(snapshotRow(tokens[idx], idx, lastSnap, stepsPerToken));
    if (stoppedAtTerminal) break;
  }
  const n = hashCounter.pasos_fisicos;
  return { rows, batches, stoppedAtTerminal, feedError, hashCounter, evitadasEsperadas: n * (n + 1) };
}
function tokenStepOp(input, summary = false) {
  return { method: "runtime.step", params: { ticks: 1, input, ...(summary ? { summary: true } : {}) } };
}
function killChild(child) {
  try { child.kill("SIGTERM"); } catch { /* already gone */ }
  setTimeout(() => { try { child.kill("SIGKILL"); } catch { /* already gone */ } }, 3000).unref?.();
}

/* ---------- route 1: MCP stdio (tools/call) ---------- */
async function executeMcpStdio({ mcpBin, projectDir, sceneRel, tokens, stepsPerToken, routeTimeoutMs }) {
  const cmd = [mcpBin, "--project-dir", projectDir];
  const child = spawn(mcpBin, ["--project-dir", projectDir], { stdio: ["pipe", "pipe", "pipe"] });
  child.stderr.on("data", () => { /* drain: stdio transport stays responsive */ });
  const rec = { comandos: [cmd.join(" ")], batches: [], launch_snapshot: null };
  let buf = "", nextId = 1;
  const pending = new Map();
  const deadline = Date.now() + routeTimeoutMs;
  child.stdout.setEncoding("utf8");
  child.stdout.on("data", (chunk) => {
    buf += chunk;
    for (;;) {
      const i = buf.indexOf("\n");
      if (i < 0) break;
      const line = buf.slice(0, i).trim(); buf = buf.slice(i + 1);
      if (!line) continue;
      let msg; try { msg = JSON.parse(line); } catch { continue; }
      if (msg.id != null && pending.has(msg.id)) { pending.get(msg.id)(msg); pending.delete(msg.id); }
    }
  });
  const send = (m) => child.stdin.write(JSON.stringify(m) + "\n");
  const request = (method, params) => new Promise((res, rej) => {
    const id = nextId++;
    const timer = setTimeout(() => { pending.delete(id); rej(new Error(`timeout ${method}`)); }, Math.max(1, deadline - Date.now()));
    timer.unref?.();
    pending.set(id, (msg) => { clearTimeout(timer); res(msg); });
    send({ jsonrpc: "2.0", id, method, params });
  });
  const call = async (name, args2) => {
    const r = await request("tools/call", { name, arguments: args2 });
    if (r.error) throw new Error(`tools/call ${name} rpc error: ${JSON.stringify(r.error).slice(0, 300)}`);
    if (r.result?.isError) throw new Error(`tools/call ${name} isError: ${JSON.stringify(r.result.structuredContent ?? r.result.content).slice(0, 300)}`);
    return r.result?.structuredContent ?? r.result;
  };
  try {
    await request("initialize", { protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "comparar-nivel3-agentico-668", version: "0.1" } });
    send({ jsonrpc: "2.0", method: "notifications/initialized" });
    const launched = await call("runtime.launch", { path: sceneRel });
    rec.launch_snapshot = launched.snapshot ?? null;
    const sid = launched.session_id;
    if (!sid) throw new Error(`runtime.launch sin session_id: ${JSON.stringify(launched).slice(0, 300)}`);
    const fed = await feedExpandedInteractive(
      (ops) => call("runtime.batch", { session_id: sid, ops }),
      tokens, stepsPerToken,
    );
    rec.batches = fed.batches;
    rec.rows = fed.rows;
    rec.feed_error = fed.feedError;
    rec.expansion = { steps_per_token: stepsPerToken, parada_terminal: fed.stoppedAtTerminal ? "primer paso terminal (online, por subpaso)" : "sin parada (sin outcome terminal)" };
    const snap = await call("runtime.inspect", { session_id: sid });
    rec.final_snapshot = snap;
    /* Recibo final completo (TASK-678): huella de cierre. */
    accountFullVisit(fed.hashCounter, snap, true);
    rec.hash_visits = hashVisitSnapshot(fed.hashCounter, fed.evitadasEsperadas);
    try { await call("runtime.close", { session_id: sid }); } catch { /* close best-effort */ }
    return rec;
  } finally {
    killChild(child);
  }
}

/* ---------- route 2: WebMCP sidecar (HTTP /v1/runtime/dispatch) ---------- */
function freePort() {
  return new Promise((res, rej) => {
    const srv = createServer();
    srv.on("error", rej);
    srv.listen(0, "127.0.0.1", () => {
      const p = srv.address().port;
      srv.close(() => res(p));
    });
  });
}
function httpJson(port, method, path, token, body) {
  return new Promise((res, rej) => {
    const payload = body === undefined ? "" : JSON.stringify(body);
    const headers = { host: `127.0.0.1:${port}`, "content-type": "application/json", "content-length": Buffer.byteLength(payload), connection: "close" };
    if (token) headers["x-studio-session"] = token;
    const req = httpRequest({ host: "127.0.0.1", port, method, path, headers }, (resp) => {
      const chunks = [];
      resp.on("data", (c) => chunks.push(c));
      resp.on("end", () => {
        const text = Buffer.concat(chunks).toString("utf8");
        let parsed = null;
        try { parsed = JSON.parse(text); } catch { /* keep null */ }
        res({ status: resp.statusCode, body: parsed, text });
      });
    });
    req.setTimeout(120000, () => req.destroy(new Error(`http ${method} ${path} timeout`)));
    req.on("error", rej);
    req.end(payload);
  });
}
async function executeWebmcp({ mcpBin, projectDir, outDir, sceneRel, tokens, stepsPerToken, routeTimeoutMs }) {
  const port = await freePort();
  mkdirSync(outDir, { recursive: true });
  const cmd = [mcpBin, "--project-dir", projectDir, "--allow-game-build", "--http-port", String(port), "--http-out-dir", outDir];
  // stdin stays an open pipe: an EOF stdin fails the stdio
  // handshake and the process exits before serving the sidecar
  // (same spawn shape as runtime_sidecar628.rs).
  const child = spawn(mcpBin, cmd.slice(1), { stdio: ["pipe", "pipe", "pipe"] });
  const rec = { comandos: [cmd.join(" ")], batches: [], launch_snapshot: null, sidecar_port: port };
  let stderrTail = "";
  child.stderr.on("data", (d) => { stderrTail = (stderrTail + d).slice(-2000); });
  rec.stderr_tail = () => stderrTail.trim().slice(-500) || null;
  try {
    let token = null;
    const deadline = Date.now() + Math.min(routeTimeoutMs, 60000);
    while (!token && Date.now() < deadline) {
      try {
        const r = await httpJson(port, "GET", "/v1/session", null, undefined);
        if (r.status === 200 && r.body?.token) token = r.body.token;
      } catch { /* sidecar still starting */ }
      if (!token) await delay(150);
    }
    if (!token) throw new Error(`sidecar no emitió token en GET /v1/session (stderr: ${stderrTail.trim().slice(-300) || "vacío"})`);
    const dispatch = async (method, params) => {
      const r = await httpJson(port, "POST", "/v1/runtime/dispatch", token, { method, params });
      if (r.status !== 200 || r.body?.ok !== true) throw new Error(`dispatch ${method} http=${r.status}: ${JSON.stringify(r.body).slice(0, 300)}`);
      return r.body.result;
    };
    const launched = await dispatch("runtime.launch", { path: sceneRel });
    rec.launch_snapshot = launched.snapshot ?? null;
    const sid = launched.session_id;
    if (!sid) throw new Error(`runtime.launch sin session_id: ${JSON.stringify(launched).slice(0, 300)}`);
    const fed = await feedExpandedInteractive(
      (ops) => dispatch("runtime.batch", { session_id: sid, ops }),
      tokens, stepsPerToken,
    );
    rec.batches = fed.batches;
    rec.rows = fed.rows;
    rec.feed_error = fed.feedError;
    rec.expansion = { steps_per_token: stepsPerToken, parada_terminal: fed.stoppedAtTerminal ? "primer paso terminal (online, por subpaso)" : "sin parada (sin outcome terminal)" };
    rec.final_snapshot = await dispatch("runtime.inspect", { session_id: sid });
    /* Recibo final completo (TASK-678): huella de cierre. */
    accountFullVisit(fed.hashCounter, rec.final_snapshot, true);
    rec.hash_visits = hashVisitSnapshot(fed.hashCounter, fed.evitadasEsperadas);
    try { await dispatch("runtime.close", { session_id: sid }); } catch { /* close best-effort */ }
    rec.stderr_tail = stderrTail.trim().slice(-500) || null;
    return rec;
  } finally {
    killChild(child);
  }
}

/* ---------- route 3: Code Mode data plan (--plan) ---------- */
/* Code Mode plans are static (no conditional steps), so the
 * first-terminal-step stop cannot be online: a probe plan
 * feeds the full expansion in chunked batches and is
 * DISCARDED; the accredited plan is truncated at the first
 * terminal tick_count observed in the probe's own step
 * snapshots. Both plans execute entirely through this route;
 * only the stopping step is learned from the probe. */
/* TASK-678 (R25-08): planOpts.stepSummary(tokenIdx, subIdx)
 * and planOpts.inspectSummary(tokenIdx) decide per op
 * whether the snapshot is requested summary (true) or full
 * (false, the default response). */
function codeModePlanSteps(sceneRel, tokenInputsList, planOpts = {}) {
  const stepSummary = planOpts.stepSummary ?? (() => true);
  const inspectSummary = planOpts.inspectSummary ?? (() => true);
  const steps = [{ id: "launch", tool: "runtime.launch", args: { path: sceneRel } }];
  let pending = [];
  let batchIdx = 0;
  const flush = () => {
    if (!pending.length) return;
    steps.push({ id: `batch${batchIdx++}`, tool: "runtime.batch", args: { session_id: "$launch.session_id", ops: pending } });
    pending = [];
  };
  tokenInputsList.forEach((inputs, tokenIdx) => {
    const ops = tokenBatchOps(inputs, {
      summaryStep: (subIdx) => stepSummary(tokenIdx, subIdx),
      summaryInspect: inspectSummary(tokenIdx),
    });
    if (pending.length + ops.length > MAX_BATCH_OPS) flush();
    pending.push(...ops);
  });
  flush();
  steps.push({ id: "close", tool: "runtime.close", args: { session_id: "$launch.session_id" } });
  return steps;
}
function runCodeModePlan({ codeModeBin, mcpBin, projectDir, sceneRel, tokenInputsList, planPath, planOpts, routeTimeoutMs }) {
  const steps = codeModePlanSteps(sceneRel, tokenInputsList, planOpts);
  mkdirSync(dirname(planPath), { recursive: true });
  writeFileSync(planPath, JSON.stringify({ version: 1, steps }, null, 2) + "\n");
  const cmdArgs = [
    "--project-dir", projectDir,
    "--plan", planPath,
    "--mcp-server", mcpBin,
    "--allow-tool", "runtime.launch",
    "--allow-tool", "runtime.batch",
    "--allow-tool", "runtime.inspect",
    "--allow-tool", "runtime.close",
    "--timeout-ms", String(routeTimeoutMs),
    "--max-calls", "32",
  ];
  const r = runSync(codeModeBin, cmdArgs, { timeoutMs: routeTimeoutMs + 120000 });
  let envelope = null;
  try { envelope = JSON.parse(r.stdout.trim()); } catch { /* diagnosed below */ }
  if (r.exit !== 0 || !envelope || envelope.ok !== true) {
    throw new Error(`editor-code-mode exit=${r.exit} outcome=${envelope?.outcome ?? null} stdout=${r.stdout.trim().slice(0, 400)}`);
  }
  const byId = Object.fromEntries((envelope.steps ?? []).map((s) => [s.id, s]));
  for (const s of envelope.steps ?? []) {
    if (!s.ok) throw new Error(`plan step ${s.id} (${s.tool}) no ok: ${JSON.stringify(s.error).slice(0, 300)}`);
  }
  const batchResults = [];
  for (const s of envelope.steps ?? []) {
    if (!s.id.startsWith("batch")) continue;
    if (!s.result) throw new Error(`plan sin resultado ${s.id}`);
    batchResults.push(s.result);
  }
  return {
    command: [codeModeBin, ...cmdArgs].join(" "),
    exit: r.exit, ms: r.ms, envelope,
    launchSnapshot: byId.launch?.result?.snapshot ?? null,
    batchResults,
    stderrTail: r.stderr.trim().slice(-500) || null,
    planSha256: sha256File(planPath),
    batchIds: (envelope.steps ?? []).filter((s) => s.id.startsWith("batch")).map((s) => s.id),
  };
}
function executeCodeMode({ codeModeBin, mcpBin, projectDir, sceneRel, tokens, stepsPerToken, routeTimeoutMs }) {
  const fullInputs = tokens.map((t) => expandTokenInputs(t, stepsPerToken));
  const hashCounter = newHashVisitCounter();
  /* TASK-678 (R25-08): the discarded probe requests every
   * snapshot summary (it only locates the first terminal
   * step by outcome/tick_count, both present in summary).
   * The accredited plan — known stop included — requests
   * summary for every intermediate step and non-terminal
   * token inspect, and full only for the terminal step,
   * its token inspect and (without a terminal) the final
   * token inspect: closing fingerprints, excluded from
   * the avoided count. The accredited plan always runs
   * separately so its final receipt is complete. */
  const probe = runCodeModePlan({ codeModeBin, mcpBin, projectDir, sceneRel, tokenInputsList: fullInputs, planPath: PROBE_PLAN_PATH, planOpts: { stepSummary: () => true, inspectSummary: () => true }, routeTimeoutMs });
  let terminalTick = null;
  probeScan:
  for (const b of probe.batchResults) {
    for (const r of b?.results ?? []) {
      if (r.method === "runtime.step" && r.ok && isTerminalOutcome(r.result?.snapshot?.match_outcome)) {
        terminalTick = r.result.snapshot.tick_count ?? null;
        break probeScan;
      }
    }
  }
  for (const b of probe.batchResults) {
    for (const r of b?.results ?? []) {
      if (r.method === "runtime.step" && r.ok) { accountSummaryVisit(hashCounter, r.result?.snapshot); hashCounter.pasos_fisicos += 1; }
      else if (r.method === "runtime.inspect" && r.ok) accountSummaryVisit(hashCounter, r.result);
    }
  }
  let accredited = null;
  let tokensFed = tokens;
  let truncated = false;
  let termTokenIdx = null;
  let lastFedTokenIdx = tokens.length - 1;
  if (terminalTick != null) {
    termTokenIdx = Math.floor((terminalTick - 1) / stepsPerToken);
    const termSubstep = terminalTick - termTokenIdx * stepsPerToken;
    lastFedTokenIdx = termTokenIdx;
    tokensFed = tokens.slice(0, termTokenIdx + 1);
    const fedInputs = fullInputs.slice(0, termTokenIdx + 1);
    fedInputs[termTokenIdx] = fedInputs[termTokenIdx].slice(0, termSubstep);
    accredited = runCodeModePlan({ codeModeBin, mcpBin, projectDir, sceneRel, tokenInputsList: fedInputs, planPath: PLAN_PATH, planOpts: {
      stepSummary: (tokenIdx, subIdx) => (tokenIdx * stepsPerToken + subIdx) < terminalTick - 1,
      inspectSummary: (tokenIdx) => tokenIdx < termTokenIdx,
    }, routeTimeoutMs });
    truncated = true;
  } else {
    accredited = runCodeModePlan({ codeModeBin, mcpBin, projectDir, sceneRel, tokenInputsList: fullInputs, planPath: PLAN_PATH, planOpts: {
      stepSummary: () => true,
      inspectSummary: (tokenIdx) => tokenIdx < lastFedTokenIdx,
    }, routeTimeoutMs });
  }
  {
    let stepGlobal = 0;
    let inspectSeen = 0;
    for (const b of accredited.batchResults) {
      for (const r of b?.results ?? []) {
        if (r.method === "runtime.step" && r.ok) {
          if (terminalTick != null && stepGlobal === terminalTick - 1) accountFullVisit(hashCounter, r.result?.snapshot, true);
          else accountSummaryVisit(hashCounter, r.result?.snapshot);
          stepGlobal += 1;
          hashCounter.pasos_fisicos += 1;
        } else if (r.method === "runtime.inspect" && r.ok) {
          if (inspectSeen === lastFedTokenIdx) accountFullVisit(hashCounter, r.result, true);
          else accountSummaryVisit(hashCounter, r.result);
          inspectSeen += 1;
        }
      }
    }
  }
  const sum1to = (n) => (n * (n + 1)) / 2;
  const totalSteps = tokens.length * stepsPerToken;
  let evitadasEsperadas = sum1to(totalSteps);
  for (let t = 1; t <= tokens.length; t++) evitadasEsperadas += t * stepsPerToken;
  if (terminalTick != null) {
    evitadasEsperadas += sum1to(terminalTick - 1);
    for (let t = 1; t <= termTokenIdx; t++) evitadasEsperadas += t * stepsPerToken;
  } else {
    evitadasEsperadas += sum1to(totalSteps);
    for (let t = 1; t < tokens.length; t++) evitadasEsperadas += t * stepsPerToken;
  }
  const rec = {
    comandos: [probe.command, accredited.command],
    exit: accredited.exit, ms: probe.ms + accredited.ms, batches: accredited.batchResults.map(batchRecord),
    launch_snapshot: accredited.launchSnapshot,
    plan_path: PLAN_PATH,
    plan_sha256: accredited.planSha256,
    probe_plan_path: PROBE_PLAN_PATH,
    probe_plan_sha256: probe.planSha256,
    stderr_tail: accredited.stderrTail,
    envelope_outcome: accredited.envelope?.outcome ?? null,
    mcp_calls: accredited.envelope?.mcp_calls ?? null,
    hash_visits: hashVisitSnapshot(hashCounter, evitadasEsperadas),
    discovery: truncated
      ? { probe: "descartado, nunca acredita", snapshots_intermedios_resumen: true, terminal_tick_count: terminalTick, terminal_token: Math.floor((terminalTick - 1) / stepsPerToken) + 1, terminal_substep: terminalTick - Math.floor((terminalTick - 1) / stepsPerToken) * stepsPerToken, plan_acreditado_truncado: true }
      : { probe: "descartado, nunca acredita", snapshots_intermedios_resumen: true, terminal_tick_count: null, plan_acreditado_truncado: false },
    expansion: { steps_per_token: stepsPerToken, parada_terminal: truncated ? "primer paso terminal (plan sonda + plan acreditado truncado, misma ruta)" : "sin parada (sin outcome terminal en la sonda)" },
    feed_error: null,
  };
  rec.rows = rowsFromBatchResults(accredited.batchResults, tokensFed, stepsPerToken);
  rec.final_snapshot = rec.rows.length ? { tick_count: rec.rows.at(-1).tick_count, match_outcome: rec.rows.at(-1).outcome, score: rec.rows.at(-1).score } : null;
  return rec;
}

/* ---------- setup, build, pattern (667 re-verification) ---------- */
const SCENE_REL = "scenes/nivel-3.scene.json";
const scenePath = join(GRAVEDAD, SCENE_REL);
const scriptPath = join(GRAVEDAD, "scripts/nivel-3.win.txt");
const sceneDoc = JSON.parse(readFileSync(scenePath, "utf8"));
const catalog = JSON.parse(readFileSync(join(GRAVEDAD, "campana.json"), "utf8"));
const pickupCount = catalog.levels.find((l) => l.id === "nivel-3")?.parameters?.pickup_count ?? null;
const rules = declaredRules(sceneDoc);
const tokensRaw = parseEntrada(readFileSync(scriptPath, "utf8"));
const unknownTokens = tokensRaw.filter((t) => !(t in TOKEN_INPUT) && t !== "RESTART");
const hasRestart = tokensRaw.includes("RESTART");
const tokens = tokensRaw.filter((t) => t !== "RESTART");
const MCP_BIN = process.env.MCP_SERVER_BIN ?? join(repoRoot, "target/debug/editor-mcp-server");
const CODEMODE_BIN = process.env.CODEMODE_BIN ?? join(repoRoot, "target/debug/editor-code-mode");
const ev = {
  tool: "scripts/comparar-nivel3-agentico.mjs", task: "TASK-670 (R24-15b successor; origin TASK-668)",
  started_at: startedAt, git_head: null, dirty_lines: null, project: GRAVEDAD,
  nivel: "nivel-3",
  reglas_declaradas: rules,
  entrada: { tokens: tokensRaw, tick_tokens: tokens.length, has_restart: hasRestart, unknown_tokens: unknownTokens },
  patron_667: null, rutas_667: null, rutas_agenticas: {}, self_test: selfTest(),
  acceptance: {}, first_failure: null, duration_ms: null,
};
if (has("--self-test")) {
  console.log(JSON.stringify(ev.self_test, null, 2));
  process.exit(ev.self_test.status === "PASS" ? 0 : 1);
}
{
  const g = runSync("git", ["rev-parse", "--short", "HEAD"]);
  ev.git_head = g.exit === 0 ? g.stdout.trim() : "unknown";
  const dirty = runSync("git", ["status", "--porcelain", "--", "crates", "scripts", "examples/lumi/campana/gravedad/project"]);
  ev.dirty_lines = dirty.stdout.trim() ? dirty.stdout.trim().split("\n").length : 0;
}
function failAt(where, detail) {
  if (!ev.first_failure) ev.first_failure = { where, detail };
  console.log(`comparar-agentico FAIL ${where}: ${detail}`);
}
ev.build = [];
if (!has("--skip-build")) {
  const tool = runSync("sh", ["-c", "command -v bld"]);
  const prefix = tool.exit === 0 && tool.stdout.trim() ? ["bld", "rust"] : [];
  const cmd = [...prefix, "cargo", "build", "-p", "editor-bevy", "-p", "editor-application", "--bin", "editor-mcp-server", "--bin", "editor-code-mode"];
  const r = runSync(cmd[0], cmd.slice(1), { timeoutMs: 1_200_000 });
  ev.build.push({ name: "agentic-bins", command: cmd.join(" "), exit: r.exit, ms: r.ms, stderr_tail: r.stderr.trim().slice(-300) || null });
  console.log(`comparar-agentico build agentic-bins: exit=${r.exit} (${r.ms} ms)`);
  if (r.exit !== 0) failAt("build:agentic-bins", `exit=${r.exit} :: ${cmd.join(" ")}`);
} else {
  console.log("comparar-agentico: --skip-build (binarios existentes en target/)");
}
ev.binaries = {
  editor_mcp_server: { path: MCP_BIN, exists: existsSync(MCP_BIN), sha256: existsSync(MCP_BIN) ? sha256File(MCP_BIN) : null },
  editor_code_mode: { path: CODEMODE_BIN, exists: existsSync(CODEMODE_BIN), sha256: existsSync(CODEMODE_BIN) ? sha256File(CODEMODE_BIN) : null },
};
/* Pattern: re-run the 667 contrast on this revision (unless
 * --skip-667 reuses its evidence JSON) and take its `play`
 * route rows as the common pattern. */
let patternRows = null;
{
  let cmd667 = null, result667 = null;
  if (!has("--skip-667")) {
    cmd667 = ["node", join("scripts", "comparar-nivel3-rutas.mjs"), "--level", "nivel-3", "--out", PATTERN_667];
    if (has("--skip-build")) cmd667.push("--skip-build");
    const r = runSync(cmd667[0], cmd667.slice(1), { timeoutMs: 1_800_000 });
    result667 = { command: cmd667.join(" "), exit: r.exit, ms: r.ms, stdout_tail: r.stdout.trim().split("\n").slice(-3).join(" | ") };
    console.log(`comparar-agentico patron-667: exit=${r.exit} (${r.ms} ms)`);
    if (r.exit !== 0) failAt("patron-667", `exit=${r.exit} :: ${cmd667.join(" ")} :: ${result667.stdout_tail}`);
  } else if (!existsSync(PATTERN_667)) {
    failAt("patron-667", `--skip-667 sin evidencia previa en ${PATTERN_667}`);
  }
  let doc667 = null;
  if (existsSync(PATTERN_667)) {
    try { doc667 = JSON.parse(readFileSync(PATTERN_667, "utf8")); } catch (e) { failAt("patron-667", `JSON ilegible: ${e.message}`); }
  }
  const n3 = doc667?.levels?.["nivel-3"];
  ev.rutas_667 = n3 ? {
    comando: cmd667 ? cmd667.join(" ") : `reusado: ${PATTERN_667}`,
    exit_667: result667?.exit ?? null,
    veredicto: n3.veredicto ?? null,
    play: n3.rutas?.play?.status ?? null,
    player: n3.rutas?.player?.status ?? null,
    ejecutor_rust_cli: n3.rutas?.ejecutor_rust_cli?.status ?? null,
    evidencias_sha256: sha256File(PATTERN_667),
  } : null;
  const playRows = n3?.rutas?.play?.rows;
  if (Array.isArray(playRows) && playRows.length > 0) {
    patternRows = playRows.filter((r) => r.kind === "tick");
    ev.patron_667 = {
      fuente: PATTERN_667, git_head: n3.revision?.git_head ?? null,
      reglas: n3.reglas ?? null,
      filas: patternRows.length,
      final: patternRows.at(-1) ?? null,
    };
  } else {
    failAt("patron-667", "sin filas de traza del nivel-3 en la ruta play de TASK-667");
  }
}

/* ---------- agentic routes contrast ---------- */
const ROUTE_TIMEOUT_MS = 300_000;
const revisionBase = {
  git_head: ev.git_head, dirty_lines: ev.dirty_lines,
  scene_sha256: sha256File(scenePath), script_sha256: sha256File(scriptPath),
  catalog_pickup_count: pickupCount,
};
function routeRevision(extra) {
  return { ...revisionBase, ...extra };
}
function notRunRecord(ruta, transporte, binPath, cause, condition) {
  return {
    ruta, transporte, status: "NOT_RUN", victory_accredited: false,
    command: null, exit: null, ms: null,
    revision_ejecutada: routeRevision({ binary_path: binPath, binary_sha256: existsSync(binPath) ? sha256File(binPath) : null }),
    reglas_host: null, batches: [], progreso: null, primer_tick_distinto: null, paridad: null,
    hash_visits: null,
    primary: null, cause, condition,
  };
}
async function runRoute(ruta, transporte, binPath, execute) {
  const t0 = Date.now();
  if (rules.error || unknownTokens.length || hasRestart || pickupCount === null || !existsSync(binPath)) {
    const cause = rules.error
      || (unknownTokens.length ? `tokens desconocidos: ${unknownTokens.join(", ")}` : "")
      || (hasRestart ? "el guion contiene RESTART y runtime.* no expone restart de partida (sin método de reinicio en RuntimeService)" : "")
      || (pickupCount === null ? "campana.json sin pickup_count para nivel-3" : "")
      || `binario ausente en ${binPath} (build previo falló o --skip-build sin compilar)`;
    const condition = hasRestart
      ? "método runtime de restart expuesto en RuntimeService y reutilizado por los tres adaptadores"
      : "compilar los binarios agénticos (quitar --skip-build) o corregir reglas/catálogo";
    return notRunRecord(ruta, transporte, binPath, cause, condition);
  }
  let rec;
  try {
    rec = await execute();
  } catch (e) {
    const condition = "adaptador disponible y alcanzable en este entorno (binario presente, transporte stdio/HTTP/plan operativo)";
    const r = notRunRecord(ruta, transporte, binPath, `no ejecutada: ${String(e?.message ?? e).slice(0, 400)}`, condition);
    r.ms = Date.now() - t0;
    return r;
  }
  const rows = rec.rows ?? [];
  const vc = victoryCheck(rows, tokens.length, pickupCount, rules.steps_per_token);
  const batchError = (rec.batches ?? []).some((b) => b.error || b.cancelled || b.ops_executed !== b.ops_requested);
  const hashAnomaly = (rec.hash_visits?.anomalias ?? 0) > 0;
  const parity = patternRows
    ? parityCheck(patternRows, rows)
    : { estado: "incomplete", first: { campo: "patron", tick_token: null, indice: null, patron: null, ruta: null, motivo: "sin filas del patrón 667 comparables" } };
  const div = parity.first;
  const snap = rec.launch_snapshot ?? {};
  const complete = vc.trace_complete && !batchError && !rec.feed_error && !hashAnomaly;
  const status = complete && vc.victory_observed && parity.estado === "complete" ? "PASS" : "FAIL";
  const out = {
    ruta, transporte, status,
    victory_accredited: Boolean(status === "PASS" && vc.victory_observed),
    command: rec.comandos?.join(" ; ") ?? null,
    exit: rec.exit ?? 0, ms: Date.now() - t0,
    revision_ejecutada: routeRevision({
      binary_path: binPath,
      binary_sha256: existsSync(binPath) ? sha256File(binPath) : null,
      scene_revision: snap.scene_revision ?? null,
      run_id: snap.run_id ?? null,
      artefact_id: snap.artefact_id ?? null,
      sidecar_port: rec.sidecar_port ?? null,
      plan_sha256: rec.plan_sha256 ?? null,
      envelope_outcome: rec.envelope_outcome ?? null,
      mcp_calls: rec.mcp_calls ?? null,
    }),
    reglas_host: {
      tick_dt_secs: snap.tick_dt_secs ?? null,
      simulation_rules_version: snap.simulation_rules_version ?? null,
      steps_per_token: snap.steps_per_token ?? null,
      declaradas: rules.id,
      declaradas_tick_dt_secs: rules.tick_dt_secs,
      declaradas_steps_per_token: rules.steps_per_token,
      honra_declaradas: snap.tick_dt_secs != null && Math.abs(snap.tick_dt_secs - rules.tick_dt_secs) <= 1e-6
        && snap.simulation_rules_version === rules.id && snap.steps_per_token === rules.steps_per_token,
      desviacion: snap.tick_dt_secs != null && Math.abs(snap.tick_dt_secs - rules.tick_dt_secs) > 1e-6
        ? `host ${snap.tick_dt_secs}s != declarado ${rules.tick_dt_secs}s (${rules.id})`
        : null,
    },
    expansion: rec.expansion ?? null,
    discovery: rec.discovery ?? null,
    feed_error: rec.feed_error ?? null,
    hash_visits: rec.hash_visits ?? null,
    batches: rec.batches ?? [],
    stderr_tail: rec.stderr_tail ?? null,
    progreso: {
      filas: vc.trace_rows, traza_completa: vc.trace_complete,
      final: rows.at(-1) ?? null,
      filas_por_token: rows,
    },
    primer_tick_distinto: div,
    paridad: { estado: parity.estado, primera: parity.first },
    primary: { ...vc, batch_error: batchError, patron_disponible: Boolean(patternRows), paridad_estado: parity.estado },
    cause: status === "PASS" ? null
      : !complete ? `traza incompleta o lote con error (filas=${vc.trace_rows}/${tokens.length} batch_error=${batchError} feed_error=${rec.feed_error ?? "ninguno"} hash_anomalias=${rec.hash_visits?.anomalias ?? 0})`
      : !vc.victory_observed ? `sin victoria observada: outcome=${vc.final_outcome} score=${vc.final_score} (catálogo pickup_count=${pickupCount})`
      : parity.estado === "incomplete" ? `victoria local sin paridad completa: campo ausente o no comparable ${JSON.stringify(div)}`
      : `victoria sin igualdad de traza: primer tick distinto=${JSON.stringify(div)}`,
  };
  if (status !== "PASS") failAt(`ruta:${ruta}`, out.cause);
  console.log(`comparar-agentico ${ruta}: ${status} final=${vc.final_outcome ?? "?"} score=${vc.final_score ?? "?"} paridad=${parity.estado} primer_tick=${div ? `${div.campo}@${div.tick_token}` : "sin-divergencia"} evitadas=${rec.hash_visits?.resumen?.entradas_evitadas ?? "?"}`);
  return out;
}
const routeDefs = [
  {
    ruta: "mcp_stdio", transporte: "editor-mcp-server stdio tools/call (runtime.launch/batch/inspect/close)", bin: MCP_BIN,
    execute: () => executeMcpStdio({ mcpBin: MCP_BIN, projectDir: GRAVEDAD, sceneRel: SCENE_REL, tokens, stepsPerToken: rules.steps_per_token, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
  {
    ruta: "webmcp_sidecar", transporte: "WebMCP host executor wire: sidecar HTTP POST /v1/runtime/dispatch con token de sesión (sin navegador; host Chrome/WebMCP real NOT_RUN heredado de TASK-628)", bin: MCP_BIN,
    execute: () => executeWebmcp({ mcpBin: MCP_BIN, projectDir: GRAVEDAD, outDir: join(repoRoot, "target/webmcp-out-668"), sceneRel: SCENE_REL, tokens, stepsPerToken: rules.steps_per_token, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
  {
    ruta: "code_mode_plan", transporte: "editor-code-mode --plan (data-plan lane TASK-625, sin proveedor/sandbox/Node)", bin: CODEMODE_BIN,
    execute: () => executeCodeMode({ codeModeBin: CODEMODE_BIN, mcpBin: MCP_BIN, projectDir: GRAVEDAD, sceneRel: SCENE_REL, tokens, stepsPerToken: rules.steps_per_token, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
];
for (const def of routeDefs) {
  ev.rutas_agenticas[def.ruta] = await runRoute(def.ruta, def.transporte, def.bin, def.execute);
}

/* ---------- verdicts per AC + evidence ---------- */
const routes = Object.values(ev.rutas_agenticas);
const patternOk = Boolean(patternRows) && ev.rutas_667?.veredicto === "PASS"
  && ev.rutas_667?.play === "PASS" && ev.rutas_667?.player === "PASS" && ev.rutas_667?.ejecutor_rust_cli === "PASS";
/* TASK-670 AC1: runtime.launch honours the declared
 * tick_dt (launch snapshot per route). AC2: this contrast
 * accredits the same trace as 667 on nivel-3, or names the
 * first remaining divergence without inherited victory. */
const executedRoutes = routes.filter((r) => r.status !== "NOT_RUN");
const ac1 = (!rules.error && executedRoutes.length > 0 && executedRoutes.every((r) => r.reglas_host?.honra_declaradas === true)) ? "PASS" : "FAIL";
const ac2RouteOk = (r) => r.status === "PASS"
  ? Boolean(r.victory_accredited && r.primary?.victory_observed && r.progreso?.traza_completa && r.paridad?.estado === "complete")
  : r.status === "FAIL"
    ? Boolean((r.primer_tick_distinto || r.paridad?.estado === "incomplete") && r.victory_accredited === false)
    : Boolean(r.cause && r.condition && r.victory_accredited === false);
const ac2 = ev.self_test.status === "FAIL" ? "FAIL"
  : (!patternOk ? "FAIL" : (routes.length === 3 && routes.every(ac2RouteOk)) ? "PASS" : "FAIL");
/* TASK-678 (R25-08) acceptance: AC1 = intermediate steps
 * consumed in summary mode with a full closing receipt per
 * executed route (terminal receipt + final snapshot taken
 * full; the online stop at the first terminal step is
 * already required for a PASS trace). AC2 = avoided visits
 * match the expected count (interactive: n(n+1) for n
 * physical steps in the step+inspect pair, closing
 * fingerprints excluded) with zero entries actually
 * visited in summary and parity complete (same result and
 * first divergence as the full-snapshot flow). */
const ac678FeedOk = (r) => (r.hash_visits?.resumen?.llamadas ?? 0) > 0
  && (r.hash_visits?.cierre?.llamadas ?? 0) > 0 && (r.hash_visits?.anomalias ?? 1) === 0;
const ac678CountOk = (r) => r.hash_visits?.resumen?.entradas_visitadas === 0
  && r.hash_visits?.evitadas_esperadas != null
  && r.hash_visits.evitadas_esperadas === r.hash_visits?.resumen?.entradas_evitadas
  && r.paridad?.estado === "complete";
const ac678_1 = executedRoutes.length > 0 && executedRoutes.every(ac678FeedOk) ? "PASS" : "FAIL";
const ac678_2 = ac678_1 === "PASS" && executedRoutes.every(ac678CountOk) ? "PASS" : "FAIL";
ev.acceptance = {
  AC1: ac1,
  AC1_detail: executedRoutes.length
    ? routes.map((r) => `${r.ruta}=${r.status} host_tick_dt=${r.reglas_host?.tick_dt_secs ?? "n/a"} version=${r.reglas_host?.simulation_rules_version ?? "n/a"} steps=${r.reglas_host?.steps_per_token ?? "n/a"} honra=${r.reglas_host?.honra_declaradas ?? "n/a"}`).join(" · ")
    : "ninguna ruta ejecutada: sin evidencia de snapshot para AC1",
  AC2: ac2,
  AC2_detail: `self-test=${ev.self_test.status} · patrón667=${patternOk ? "PASS" : "no-PASS"} · victoria acreditada solo con victoria local (traza física completa tick_count 6,12,...; terminal en intervalo + win + score pleno) Y paridad complete vs patrón (token, tick_token, score, outcome, paso y posición finita dentro de tolerancia comparables en cada fila); paridad incomplete (campo ausente/no comparable) o divergent nombra campo/índice sin acreditar victoria (ningún resumen sin traza acredita) · NOT_RUN sin victoria: ${routes.filter((r) => r.status === "NOT_RUN").map((r) => r.ruta).join(",") || "ninguna"} · rutas sin victoria acreditada: ${routes.filter((r) => !r.victory_accredited).map((r) => `${r.ruta}${r.primer_tick_distinto ? ` primera-divergencia=${r.primer_tick_distinto.campo}@${r.primer_tick_distinto.tick_token}` : ""}`).join(",") || "ninguna"}`,
  por_ruta: Object.fromEntries(routes.map((r) => [r.ruta, r.status])),
  rutas_667_nivel3: ev.rutas_667 ? { veredicto: ev.rutas_667.veredicto, play: ev.rutas_667.play, player: ev.rutas_667.player, ejecutor_rust_cli: ev.rutas_667.ejecutor_rust_cli } : null,
  AC_T678_1: ac678_1,
  AC_T678_1_detail: routes.map((r) => `${r.ruta}: resumen_llamadas=${r.hash_visits?.resumen?.llamadas ?? "n/a"} cierre_llamadas=${r.hash_visits?.cierre?.llamadas ?? "n/a"} anomalias=${r.hash_visits?.anomalias ?? "n/a"}`).join(" · "),
  AC_T678_2: ac678_2,
  AC_T678_2_detail: `${routes.map((r) => `${r.ruta}: evitadas=${r.hash_visits?.resumen?.entradas_evitadas ?? "n/a"} esperadas=${r.hash_visits?.evitadas_esperadas ?? "n/a"} visitadas_resumen=${r.hash_visits?.resumen?.entradas_visitadas ?? "n/a"} visitadas_cierre_excluidas=${r.hash_visits?.cierre?.entradas_visitadas ?? "n/a"} paridad=${r.paridad?.estado ?? "n/a"}`).join(" · ")} · huellas de cierre excluidas del recuento de evitadas`,
};
const anyFail = !patternOk || ac1 === "FAIL" || ac2 === "FAIL" || ac678_1 === "FAIL" || ac678_2 === "FAIL" || routes.some((r) => r.status === "FAIL");
ev.verdict = anyFail ? "FAIL" : (routes.some((r) => r.status === "NOT_RUN") ? "PARTIAL" : "PASS");
ev.duration_ms = Date.now() - Date.parse(startedAt);
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(ev, null, 2) + "\n");
console.log(`comparar-agentico: verdict=${ev.verdict} AC1=${ev.acceptance.AC1} AC2=${ev.acceptance.AC2} T678_AC1=${ev.acceptance.AC_T678_1} T678_AC2=${ev.acceptance.AC_T678_2} self_test=${ev.self_test.status}`);
for (const r of routes) console.log(`comparar-agentico ${r.ruta}: ${r.status} victory_accredited=${r.victory_accredited} progreso=${r.progreso ? `${r.progreso.filas}/${tokens.length}` : "NOT_RUN"} primer_tick=${r.primer_tick_distinto ? `${r.primer_tick_distinto.campo}@${r.primer_tick_distinto.tick_token}` : "n/a"} evitadas=${r.hash_visits?.resumen?.entradas_evitadas ?? "n/a"}`);
console.log(`comparar-agentico: evidencia ${OUT}`);
process.exit(anyFail ? 1 : 0);
