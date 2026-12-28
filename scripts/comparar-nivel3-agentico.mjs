#!/usr/bin/env node
/**
 * comparar-nivel3-agentico.mjs — TASK-668 (R24-15b) agentic contrast.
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
 * Feeding (one intention, batches): each 100 ms script token is
 * one held TickInput (play_script.rs grammar, TASK-659). Per
 * token the route runs ONE runtime.batch chunk containing, per
 * token, {runtime.step ticks:1 input} + {runtime.inspect}, so
 * every token leaves an observed snapshot row (tick_count,
 * Player translation, score/total_pickups, match_outcome).
 * Batch caps respected: <=100 ops per batch (50 tokens),
 * <=10000 cumulative ticks; validated in Rust before execution.
 *
 * Declared-rules deviation (recorded per route, never hidden):
 * nivel-3 declares sim-rules-v2-60hz (tick 1/60 s, token =
 * 6 steps, SimulationRulesVersion::expand_token), but the
 * agentic host launches its HeadlessRunner at the default
 * 0.1 s tick (runtime_service.rs launch: HeadlessOptions
 * default; its snapshot reports tick_dt_secs). No launch
 * parameter changes it. The route therefore feeds one 100 ms
 * tick per token — the same physical intention — under
 * sim-rules-v1-10hz physics, and the contrast reports the
 * first token where progress departs from the pattern.
 *
 * Verdicts per route: PASS only with primary executed evidence
 * (complete per-token trace, final outcome win, full score)
 * AND no divergence vs the pattern. Executed without victory
 * or with a first divergence is FAIL. Never executed (binary
 * or host unavailable, transport refused) is NOT_RUN with
 * cause + condition and victory never accredited: a summary
 * without a trace proves nothing about tick equality.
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

/* ---------- shared grammar (mirror of play_script.rs, TASK-659) ---------- */
const TOKEN_INPUT = {
  L: { left: true }, LEFT: { left: true },
  R: { right: true }, RIGHT: { right: true },
  J: { jump: true }, JUMP: { jump: true },
  RJ: { right: true, jump: true }, LJ: { left: true, jump: true },
  ".": {}, "-": {}, NONE: {},
};
function parseEntrada(scriptText) {
  const tokens = [];
  for (const raw of scriptText.split(/[\s,]+/)) {
    if (!raw || raw.startsWith("#")) continue;
    tokens.push(raw.toUpperCase());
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
function snapshotRow(token, idx, snap) {
  const focus = snap?.focus_entity ?? "Player";
  const ent = (snap?.entities ?? []).find((e) => e.name === focus);
  const tr = ent?.translation;
  return {
    tick_token: idx + 1, token,
    player: Array.isArray(tr) ? [tr[0], tr[1]] : null,
    score: `${snap?.score ?? "?"}/${snap?.total_pickups ?? "?"}`,
    outcome: snap?.match_outcome ?? null,
    tick_count: snap?.tick_count ?? null,
  };
}
/* Primary evidence only: a final summary without a complete
 * per-token trace never accredits victory. */
function victoryCheck(rows, tokenCount, pickupCount) {
  const sequential = rows.every((r, i) => r.tick_token === i + 1 && r.tick_count === i + 1);
  const complete = rows.length === tokenCount && sequential;
  const last = rows.at(-1);
  const full = last?.score === `${pickupCount}/${pickupCount}`;
  return {
    trace_complete: complete,
    trace_rows: rows.length,
    final_outcome: last?.outcome ?? null,
    final_score: last?.score ?? null,
    victory_observed: Boolean(complete && last?.outcome === "win" && full),
  };
}
/* First divergence vs the 667 pattern rows (play route). Field
 * order per token: score, outcome, player (beyond PLAYER_TOL). */
function firstDivergence(patternRows, routeRows) {
  const n = Math.max(patternRows.length, routeRows.length);
  for (let i = 0; i < n; i++) {
    const p = patternRows[i], r = routeRows[i];
    if (!p || !r) return { tick_token: (p ?? r).tick_token, campo: "filas", patron: p ?? null, ruta: r ?? null };
    if (r.score !== p.score) return { tick_token: r.tick_token, campo: "score", patron: p.score, ruta: r.score };
    if (r.outcome !== p.outcome) return { tick_token: r.tick_token, campo: "outcome", patron: p.outcome, ruta: r.outcome };
    const pp = parsePlayerStr(p.player);
    if (pp && r.player && (Math.abs(r.player[0] - pp[0]) > PLAYER_TOL || Math.abs(r.player[1] - pp[1]) > PLAYER_TOL)) {
      return { tick_token: r.tick_token, campo: "player", patron: p.player, ruta: r.player };
    }
  }
  return null;
}

/* ---------- self-test of AC1/AC2 logic (same functions as runs) ---------- */
function selfTest() {
  const P = [
    { tick_token: 1, token: ".", player: "(0,0)", score: "0/4", outcome: "playing" },
    { tick_token: 2, token: "R", player: "(20,0)", score: "1/4", outcome: "playing" },
    { tick_token: 3, token: "RJ", player: "(30,50)", score: "4/4", outcome: "win" },
  ];
  const eqRows = P.map((p) => ({ tick_token: p.tick_token, token: p.token, player: parsePlayerStr(p.player), score: p.score, outcome: p.outcome, tick_count: p.tick_token }));
  const eqOk = firstDivergence(P, eqRows) === null && victoryCheck(eqRows, 3, 4).victory_observed;
  const divRows = structuredClone(eqRows); divRows[1].score = "0/4";
  const div = firstDivergence(P, divRows);
  const divOk = div?.campo === "score" && div?.tick_token === 2;
  /* Summary without trace: final row claims win but the trace
   * is truncated — victory must NOT be accredited. */
  const truncated = eqRows.slice(0, 2);
  const truncOk = !victoryCheck(truncated, 3, 4).victory_observed && victoryCheck(truncated, 3, 4).trace_complete === false;
  /* Executed without victory: complete trace, outcome playing. */
  const noWin = structuredClone(eqRows); noWin[2].outcome = "playing"; noWin[2].score = "3/4";
  const noWinOk = !victoryCheck(noWin, 3, 4).victory_observed && victoryCheck(noWin, 3, 4).trace_complete;
  const ok = eqOk && divOk && truncOk && noWinOk;
  return {
    status: ok ? "PASS" : "FAIL",
    detail: {
      identical_trace_no_divergence_and_victory: eqOk,
      first_divergence_score_at_token2: divOk,
      summary_without_trace_never_accredits_victory: truncOk,
      complete_trace_without_win_not_victory: noWinOk,
      divergence_found: div,
    },
  };
}

/* ---------- batch feeding shared by the three routes ---------- */
const TOKENS_PER_BATCH = 50; // 2 ops/token (step+inspect) <= MAX_BATCH_OPS=100
function batchOpsFor(tokensChunk, offset) {
  const ops = [];
  tokensChunk.forEach((t, i) => {
    ops.push({ method: "runtime.step", params: { ticks: 1, input: TOKEN_INPUT[t] } });
    ops.push({ method: "runtime.inspect", params: {} });
  });
  return ops;
}
function rowsFromBatchResults(batchResults, tokens, offset) {
  const rows = [];
  batchResults.forEach((b, bi) => {
    const results = b?.results ?? [];
    results.forEach((rec, ri) => {
      if (rec.method === "runtime.inspect" && rec.ok) {
        const idx = offset + bi * TOKENS_PER_BATCH + Math.floor(ri / 2);
        rows.push(snapshotRow(tokens[idx], idx, rec.result));
      }
    });
  });
  return rows;
}
function killChild(child) {
  try { child.kill("SIGTERM"); } catch { /* already gone */ }
  setTimeout(() => { try { child.kill("SIGKILL"); } catch { /* already gone */ } }, 3000).unref?.();
}

/* ---------- route 1: MCP stdio (tools/call) ---------- */
async function executeMcpStdio({ mcpBin, projectDir, sceneRel, tokens, routeTimeoutMs }) {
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
    const batchResults = [];
    for (let off = 0; off < tokens.length; off += TOKENS_PER_BATCH) {
      const chunk = tokens.slice(off, off + TOKENS_PER_BATCH);
      const b = await call("runtime.batch", { session_id: sid, ops: batchOpsFor(chunk, off) });
      batchResults.push(b);
      rec.batches.push({ ops_requested: b.ops_requested, ops_executed: b.ops_executed, cost: b.cost, error: b.error ?? null, cancelled: b.cancelled ?? null });
    }
    const snap = await call("runtime.inspect", { session_id: sid });
    rec.final_snapshot = snap;
    try { await call("runtime.close", { session_id: sid }); } catch { /* close best-effort */ }
    rec.rows = rowsFromBatchResults(batchResults, tokens, 0);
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
async function executeWebmcp({ mcpBin, projectDir, outDir, sceneRel, tokens, routeTimeoutMs }) {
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
    const batchResults = [];
    for (let off = 0; off < tokens.length; off += TOKENS_PER_BATCH) {
      const chunk = tokens.slice(off, off + TOKENS_PER_BATCH);
      const b = await dispatch("runtime.batch", { session_id: sid, ops: batchOpsFor(chunk, off) });
      batchResults.push(b);
      rec.batches.push({ ops_requested: b.ops_requested, ops_executed: b.ops_executed, cost: b.cost, error: b.error ?? null, cancelled: b.cancelled ?? null });
    }
    rec.final_snapshot = await dispatch("runtime.inspect", { session_id: sid });
    try { await dispatch("runtime.close", { session_id: sid }); } catch { /* close best-effort */ }
    rec.rows = rowsFromBatchResults(batchResults, tokens, 0);
    rec.stderr_tail = stderrTail.trim().slice(-500) || null;
    return rec;
  } finally {
    killChild(child);
  }
}

/* ---------- route 3: Code Mode data plan (--plan) ---------- */
function executeCodeMode({ codeModeBin, mcpBin, projectDir, sceneRel, tokens, routeTimeoutMs }) {
  const steps = [{ id: "launch", tool: "runtime.launch", args: { path: sceneRel } }];
  for (let off = 0; off < tokens.length; off += TOKENS_PER_BATCH) {
    const chunk = tokens.slice(off, off + TOKENS_PER_BATCH);
    steps.push({
      id: `batch${off}`,
      tool: "runtime.batch",
      args: { session_id: "$launch.session_id", ops: batchOpsFor(chunk, off) },
    });
  }
  steps.push({ id: "close", tool: "runtime.close", args: { session_id: "$launch.session_id" } });
  mkdirSync(dirname(PLAN_PATH), { recursive: true });
  writeFileSync(PLAN_PATH, JSON.stringify({ version: 1, steps }, null, 2) + "\n");
  const cmdArgs = [
    "--project-dir", projectDir,
    "--plan", PLAN_PATH,
    "--mcp-server", mcpBin,
    "--allow-tool", "runtime.launch",
    "--allow-tool", "runtime.batch",
    "--allow-tool", "runtime.inspect",
    "--allow-tool", "runtime.close",
    "--timeout-ms", String(routeTimeoutMs),
    "--max-calls", "32",
  ];
  const r = runSync(codeModeBin, cmdArgs, { timeoutMs: routeTimeoutMs + 120000 });
  const rec = {
    comandos: [[codeModeBin, ...cmdArgs].join(" ")],
    exit: r.exit, ms: r.ms, batches: [],
    launch_snapshot: null, plan_path: PLAN_PATH, plan_sha256: sha256File(PLAN_PATH),
    stderr_tail: r.stderr.trim().slice(-500) || null,
  };
  let envelope = null;
  try { envelope = JSON.parse(r.stdout.trim()); } catch { /* diagnosed below */ }
  rec.envelope_outcome = envelope?.outcome ?? null;
  rec.mcp_calls = envelope?.mcp_calls ?? null;
  if (r.exit !== 0 || !envelope || envelope.ok !== true) {
    throw new Error(`editor-code-mode exit=${r.exit} outcome=${rec.envelope_outcome} stdout=${r.stdout.trim().slice(0, 400)}`);
  }
  const byId = Object.fromEntries((envelope.steps ?? []).map((s) => [s.id, s]));
  for (const s of envelope.steps ?? []) {
    if (!s.ok) throw new Error(`plan step ${s.id} (${s.tool}) no ok: ${JSON.stringify(s.error).slice(0, 300)}`);
  }
  rec.launch_snapshot = byId.launch?.result?.snapshot ?? null;
  const batchResults = [];
  for (let off = 0; off < tokens.length; off += TOKENS_PER_BATCH) {
    const b = byId[`batch${off}`]?.result;
    if (!b) throw new Error(`plan sin resultado batch${off}`);
    batchResults.push(b);
    rec.batches.push({ ops_requested: b.ops_requested, ops_executed: b.ops_executed, cost: b.cost, error: b.error ?? null, cancelled: b.cancelled ?? null });
  }
  rec.rows = rowsFromBatchResults(batchResults, tokens, 0);
  rec.final_snapshot = rec.rows.length ? { tick_count: rec.rows.at(-1).tick_count } : null;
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
  tool: "scripts/comparar-nivel3-agentico.mjs", task: "TASK-668 (R24-15b)",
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
    reglas_host: null, batches: [], progreso: null, primer_tick_distinto: null,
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
  const vc = victoryCheck(rows, tokens.length, pickupCount);
  const batchError = (rec.batches ?? []).some((b) => b.error || b.cancelled || b.ops_executed !== b.ops_requested);
  const div = patternRows ? firstDivergence(patternRows, rows) : null;
  const snap = rec.launch_snapshot ?? {};
  const complete = vc.trace_complete && !batchError;
  const status = complete && vc.victory_observed && div === null ? "PASS" : "FAIL";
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
      declaradas: rules.id,
      declaradas_tick_dt_secs: rules.tick_dt_secs,
      desviacion: snap.tick_dt_secs != null && Math.abs(snap.tick_dt_secs - rules.tick_dt_secs) > 1e-9
        ? `host ${snap.tick_dt_secs}s != declarado ${rules.tick_dt_secs}s (${rules.id}): runtime.launch no acepta tick_dt y usa el default 0.1s`
        : null,
    },
    batches: rec.batches ?? [],
    stderr_tail: rec.stderr_tail ?? null,
    progreso: {
      filas: vc.trace_rows, traza_completa: vc.trace_complete,
      final: rows.at(-1) ?? null,
      filas_por_token: rows,
    },
    primer_tick_distinto: div,
    primary: { ...vc, batch_error: batchError, patron_disponible: Boolean(patternRows) },
    cause: status === "PASS" ? null
      : !complete ? `traza incompleta o lote con error (filas=${vc.trace_rows}/${tokens.length} batch_error=${batchError})`
      : !vc.victory_observed ? `sin victoria observada: outcome=${vc.final_outcome} score=${vc.final_score} (catálogo pickup_count=${pickupCount})`
      : `victoria sin igualdad de traza: primer tick distinto=${JSON.stringify(div)}`,
  };
  if (status !== "PASS") failAt(`ruta:${ruta}`, out.cause);
  console.log(`comparar-agentico ${ruta}: ${status} final=${vc.final_outcome ?? "?"} score=${vc.final_score ?? "?"} primer_tick=${div ? `${div.campo}@${div.tick_token}` : "sin-divergencia"}`);
  return out;
}
const routeDefs = [
  {
    ruta: "mcp_stdio", transporte: "editor-mcp-server stdio tools/call (runtime.launch/batch/inspect/close)", bin: MCP_BIN,
    execute: () => executeMcpStdio({ mcpBin: MCP_BIN, projectDir: GRAVEDAD, sceneRel: SCENE_REL, tokens, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
  {
    ruta: "webmcp_sidecar", transporte: "WebMCP host executor wire: sidecar HTTP POST /v1/runtime/dispatch con token de sesión (sin navegador; host Chrome/WebMCP real NOT_RUN heredado de TASK-628)", bin: MCP_BIN,
    execute: () => executeWebmcp({ mcpBin: MCP_BIN, projectDir: GRAVEDAD, outDir: join(repoRoot, "target/webmcp-out-668"), sceneRel: SCENE_REL, tokens, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
  {
    ruta: "code_mode_plan", transporte: "editor-code-mode --plan (data-plan lane TASK-625, sin proveedor/sandbox/Node)", bin: CODEMODE_BIN,
    execute: () => executeCodeMode({ codeModeBin: CODEMODE_BIN, mcpBin: MCP_BIN, projectDir: GRAVEDAD, sceneRel: SCENE_REL, tokens, routeTimeoutMs: ROUTE_TIMEOUT_MS }),
  },
];
for (const def of routeDefs) {
  ev.rutas_agenticas[def.ruta] = await runRoute(def.ruta, def.transporte, def.bin, def.execute);
}

/* ---------- verdicts per AC + evidence ---------- */
const routes = Object.values(ev.rutas_agenticas);
const patternOk = Boolean(patternRows) && ev.rutas_667?.veredicto === "PASS"
  && ev.rutas_667?.play === "PASS" && ev.rutas_667?.player === "PASS" && ev.rutas_667?.ejecutor_rust_cli === "PASS";
const ac1RouteOk = (r) => r.status === "NOT_RUN"
  ? Boolean(r.cause && r.condition)
  : Boolean(r.progreso?.traza_completa && r.progreso?.filas === tokens.length && !r.primary?.batch_error && "primer_tick_distinto" in r);
const ac1 = !patternOk ? "FAIL"
  : (routes.length === 3 && routes.every(ac1RouteOk) && routes.some((r) => r.status !== "NOT_RUN")) ? "PASS" : "FAIL";
const ac2 = ev.self_test.status === "FAIL" ? "FAIL"
  : (!patternOk ? "FAIL"
    : (routes.every((r) => (r.victory_accredited === false || (r.status === "PASS" && r.primary?.victory_observed && r.progreso?.traza_completa))
      && (r.status !== "NOT_RUN" || (r.cause && r.condition && r.victory_accredited === false)))) ? "PASS" : "FAIL");
ev.acceptance = {
  AC1: ac1,
  AC1_detail: patternOk
    ? routes.map((r) => `${r.ruta}=${r.status} progreso=${r.progreso ? `${r.progreso.filas}/${tokens.length} final=${r.primary.final_score}/${r.primary.final_outcome}` : "NOT_RUN"} primer_tick=${r.primer_tick_distinto ? `${r.primer_tick_distinto.campo}@${r.primer_tick_distinto.tick_token}` : (r.status === "NOT_RUN" ? "n/a" : "sin-divergencia")}`).join(" · ")
    : `patrón 667 no PASS en esta revisión (veredicto=${ev.rutas_667?.veredicto ?? "sin-evidencia"} play=${ev.rutas_667?.play ?? "?"} player=${ev.rutas_667?.player ?? "?"} ejecutor=${ev.rutas_667?.ejecutor_rust_cli ?? "?"})`,
  AC2: ac2,
  AC2_detail: `self-test=${ev.self_test.status} · victoria solo acreditada con traza completa+win+score pleno (ningún resumen sin traza acredita) · NOT_RUN sin victoria: ${routes.filter((r) => r.status === "NOT_RUN").map((r) => r.ruta).join(",") || "ninguna"} · rutas sin victoria con victory_accredited=false: ${routes.filter((r) => !r.victory_accredited).map((r) => r.ruta).join(",") || "ninguna"}`,
  por_ruta: Object.fromEntries(routes.map((r) => [r.ruta, r.status])),
  rutas_667_nivel3: ev.rutas_667 ? { veredicto: ev.rutas_667.veredicto, play: ev.rutas_667.play, player: ev.rutas_667.player, ejecutor_rust_cli: ev.rutas_667.ejecutor_rust_cli } : null,
};
const anyFail = !patternOk || ac1 === "FAIL" || ac2 === "FAIL" || routes.some((r) => r.status === "FAIL");
ev.verdict = anyFail ? "FAIL" : (routes.some((r) => r.status === "NOT_RUN") ? "PARTIAL" : "PASS");
ev.duration_ms = Date.now() - Date.parse(startedAt);
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(ev, null, 2) + "\n");
console.log(`comparar-agentico: verdict=${ev.verdict} AC1=${ev.acceptance.AC1} AC2=${ev.acceptance.AC2} self_test=${ev.self_test.status}`);
for (const r of routes) console.log(`comparar-agentico ${r.ruta}: ${r.status} victory_accredited=${r.victory_accredited} progreso=${r.progreso ? `${r.progreso.filas}/${tokens.length}` : "NOT_RUN"} primer_tick=${r.primer_tick_distinto ? `${r.primer_tick_distinto.campo}@${r.primer_tick_distinto.tick_token}` : "n/a"}`);
console.log(`comparar-agentico: evidencia ${OUT}`);
process.exit(anyFail ? 1 : 0);
