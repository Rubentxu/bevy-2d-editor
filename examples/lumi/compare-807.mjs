#!/usr/bin/env node
/**
 * TASK-807 — repeat ONE LUMI edit (a painted cell + a movement rule
 * bound to an actor) through every applicable channel and compare:
 *
 *   edit (same semantic ops on every lane, on byte-identical staged
 *   copies of examples/lumi/sdk/project):
 *     1. asset.paint_tile  levels/nivel807 layer=ground cell (2,0)
 *        tileset=tiles/main local_index=1 (expected_revision CAS)
 *     2. logic.add_node sensor_right  sensor.key_pressed {key:ArrowRight}
 *     3. logic.add_node act_right     actuator.set_velocity {right,220}
 *     4. logic.connect sensor_right.pressed -> act_right.trigger
 *     5. logic.validate (issues recorded)
 *     6. logic.bind -> guardian (expected_revision CAS)
 *   plus read/reveal ops around them (asset.open, logic.open,
 *   scene.get, and the final asset.open/scene read-back that
 *   reveals the modified objects).
 *   Staging (identical pre-state on every copy, done once via the
 *   CLI and declared as setup, not measured): asset-create
 *   levels/nivel807 --role level, asset-create-tile-layer ground,
 *   logic-create logic/movimiento807. Staging fixes the generated
 *   asset ids so lane results are byte-comparable.
 *
 * Lanes:
 *   rust-service  editor-application SceneService in-process
 *                 (examples/task807_service.rs; 0 transport trips)
 *   cli           editor-scene-cli subprocess per op
 *   sdk           editor-sdk-server persistent NDJSON (args parity)
 *   mcp           editor-mcp-server stdio JSON-RPC tools/call
 *   codemode      editor-code-mode --plan (in-process plan, TASK-625)
 *                 + --program fail-closed probe (OpenSandbox absent
 *                 here -> declared NOT_RUN, never a pass)
 *   gui / webmcp  browser lanes: executed only when the focal
 *                 Playwright evidence artifact exists
 *                 (TASK807_GUI_EVIDENCE / TASK807_WEBMCP_EVIDENCE);
 *                 otherwise NOT_RUN with the environment cause.
 *
 * Per lane: semantic ops, transport trips, payload bytes, wall ms,
 * cold round (first run) vs hot round (second run, same process
 * where the lane has one). Then, per edited copy, an INDEPENDENT
 * read from disk (cell, graph, identity, binding, sha256 revisions)
 * that does not go through any lane; a replay first-effect probe
 * (SDK runtime playback vs the unedited staged copy) and an
 * evaluator probe (task807_eval_probe over the stored graph) —
 * see examples/lumi/comparativa-807.md for the declared headless
 * registration limit those two readings expose.
 * AC3 probes: expired/closed runtime session + stale revision,
 * runtime.run cancellation mid-flight, batch-vs-step comparison,
 * and the FixedUpdate static evidence (no agent dispatch is
 * registered in FixedUpdate; ProcessorApply call sites are plain
 * calls). Tokens: NOT_RUN on every lane (no LLM in this loop).
 *
 * Usage (repo root; build first):
 *   bld rust cargo build -p editor-bevy --bin editor-scene-cli \
 *     --bin editor-sdk-server --bin editor-mcp-server --bin play-scene
 *   bld rust cargo build -p editor-application --bin editor-code-mode \
 *     --example task807_service
 *   bld rust cargo build -p editor-bevy --example task807_eval_probe
 *   node examples/lumi/compare-807.mjs [--keep-copies] [--only a,b]
 * Exit: 0 = every executed lane PASS and cross-lane comparison
 * equal (declared NOT_RUN/PARTIAL browser lanes do not fail the
 * run, TASK-619 precedent; they are named in the summary);
 *       1 = a lane failed or the comparison diverged;
 *       2 = a required binary is missing.
 * Output: TASK807[...] JSON lines + a TASK807SUMMARY line.
 */
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync, existsSync, mkdtempSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync,
} from "node:fs";
import { tmpdir, homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../..");
const keepCopies = process.argv.includes("--keep-copies");
const onlyArg = process.argv.indexOf("--only");
const only = onlyArg >= 0 ? new Set(process.argv[onlyArg + 1].split(",")) : null;
const want = (lane) => !only || only.has(lane);

const SCENE = "scenes/el-despertar.scene.json";
const ASSET = "levels/nivel807";
const LAYER = "ground";
const TILESET = "tiles/main";
const CELL = { x: 2, y: 0, localIndex: 1 };
const GRAPH = "logic/movimiento807";
const ACTOR = "guardian";
const SENSOR = { nodeId: "sensor_right", type: "sensor.key_pressed", fields: { key: "ArrowRight" } };
const ACTUATOR = { nodeId: "act_right", type: "actuator.set_velocity", fields: { direction: "right", speed: 220 } };

const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const log = (name, data) => console.log(`TASK807[${name}] ` + JSON.stringify(data));
function fail(message) { log("FAIL", { message }); process.exit(1); }
function check(cond, label, extra = {}) {
  if (!cond) fail(`ASSERT FAILED: ${label}`);
  log("PASS", { label, ...extra });
}
const shortRev = (r) => (typeof r === "string" ? r.slice(0, 12) : r ?? null);

function targetDirCandidates() {
  const out = [];
  if (process.env.CARGO_TARGET_DIR) out.push(process.env.CARGO_TARGET_DIR);
  for (const cfg of [join(repoRoot, ".cargo/config.toml"), join(homedir(), ".cargo/config.toml")]) {
    try {
      const m = readFileSync(cfg, "utf8").match(/target-dir\s*=\s*"([^"]+)"/);
      if (m) out.push(m[1]);
    } catch { /* optional */ }
  }
  out.push(join(repoRoot, "target"));
  return out;
}
function locateBin(name, envName, subdir = "") {
  const candidates = [];
  if (process.env[envName]) candidates.push(resolve(process.env[envName]));
  for (const base of targetDirCandidates()) {
    candidates.push(join(base, "debug", subdir, name), join(base, "release", subdir, name));
  }
  for (const c of candidates) if (existsSync(c)) return c;
  fail(`${name} not found (looked in: ${candidates.join(", ")}); build with bld rust or set ${envName}`);
}
const CLI = locateBin("editor-scene-cli", "EDITOR_SCENE_CLI");
const SDK_SERVER = locateBin("editor-sdk-server", "EDITOR_SDK_SERVER");
const MCP_SERVER = locateBin("editor-mcp-server", "EDITOR_MCP_SERVER");
const CODEMODE = locateBin("editor-code-mode", "EDITOR_CODE_MODE");
const SVC_EXAMPLE = locateBin("task807_service", "TASK807_SERVICE", "examples");
const EVAL_PROBE = locateBin("task807_eval_probe", "TASK807_EVAL_PROBE", "examples");

function runSync(bin, argv, timeout = 120_000) {
  const t0 = Date.now();
  const r = spawnSync(bin, argv, { encoding: "utf8", timeout });
  const ms = Date.now() - t0;
  let json = null;
  try { json = JSON.parse((r.stdout ?? "").trim().split("\n").filter(Boolean).pop() ?? ""); } catch { /* human text */ }
  return { ms, status: r.status, stdout: r.stdout ?? "", stderr: r.stderr ?? "", json, bytes: (r.stdout ?? "").length + (r.stderr ?? "").length };
}

/** Persistent NDJSON client (SDK server). */
class NdjsonClient {
  constructor(bin, argv) {
    this.child = spawn(bin, argv, { stdio: ["pipe", "pipe", "pipe"] });
    this.buf = "";
    this.pending = new Map();
    this.nextId = 1;
    this.bytes = 0;
    this.stderr = "";
    this.child.stderr.setEncoding("utf8");
    this.child.stderr.on("data", (d) => { this.stderr += d; });
    this.child.stdout.setEncoding("utf8");
    this.child.stdout.on("data", (d) => {
      this.buf += d;
      let i;
      while ((i = this.buf.indexOf("\n")) >= 0) {
        const line = this.buf.slice(0, i); this.buf = this.buf.slice(i + 1);
        if (!line.trim()) continue;
        this.bytes += Buffer.byteLength(line) + 1;
        const msg = JSON.parse(line);
        this.pending.get(msg.id)?.(msg);
        this.pending.delete(msg.id);
      }
    });
  }
  call(payload) {
    const id = this.nextId++;
    const line = JSON.stringify({ id, ...payload });
    this.bytes += Buffer.byteLength(line) + 1;
    return new Promise((res, rej) => {
      this.pending.set(id, res);
      const timer = setTimeout(() => rej(new Error(`timeout waiting for id ${id}`)), 120_000);
      this.pending.set(id, (m) => { clearTimeout(timer); res(m); });
      this.child.stdin.write(line + "\n");
    });
  }
  async close() {
    try { this.child.stdin.end(); } catch { /* already gone */ }
    await Promise.race([
      new Promise((r) => this.child.on("exit", r)),
      new Promise((r) => setTimeout(r, 3000)),
    ]);
    if (this.child.exitCode === null) this.child.kill("SIGKILL");
  }
}

/** Persistent JSON-RPC client (MCP server over stdio). */
class McpClient {
  constructor(bin, argv) {
    this.child = spawn(bin, argv, { stdio: ["pipe", "pipe", "pipe"] });
    this.buf = "";
    this.pending = new Map();
    this.nextId = 1;
    this.bytes = 0;
    this.child.stdout.setEncoding("utf8");
    this.child.stdout.on("data", (d) => {
      this.buf += d;
      let i;
      while ((i = this.buf.indexOf("\n")) >= 0) {
        const line = this.buf.slice(0, i); this.buf = this.buf.slice(i + 1);
        if (!line.trim()) continue;
        const msg = JSON.parse(line);
        if (msg.id === undefined) continue;
        this.bytes += Buffer.byteLength(line) + 1;
        this.pending.get(msg.id)?.(msg);
        this.pending.delete(msg.id);
      }
    });
  }
  request(method, params) {
    const id = this.nextId++;
    const line = JSON.stringify({ jsonrpc: "2.0", id, method, params });
    this.bytes += Buffer.byteLength(line) + 1;
    return new Promise((res, rej) => {
      const timer = setTimeout(() => rej(new Error(`timeout waiting for ${method}`)), 120_000);
      this.pending.set(id, (m) => { clearTimeout(timer); res(m); });
      this.child.stdin.write(line + "\n");
    });
  }
  notify(method, params) {
    this.child.stdin.write(JSON.stringify({ jsonrpc: "2.0", method, params }) + "\n");
  }
  async handshake() {
    const r = await this.request("initialize", {
      protocolVersion: "2024-11-05", capabilities: {}, clientInfo: { name: "task807", version: "1" },
    });
    if (r.error) throw new Error(`initialize failed: ${JSON.stringify(r.error)}`);
    this.notify("notifications/initialized", {});
    return r.result;
  }
  async callTool(name, args) {
    const r = await this.request("tools/call", { name, arguments: args });
    if (r.error) return { error: r.error, structured: null };
    const result = r.result ?? {};
    return { error: result.isError ? (result.structuredContent ?? result) : null, structured: result.structuredContent ?? null, raw: result };
  }
  async close() {
    try { this.child.stdin.end(); } catch { /* gone */ }
    await Promise.race([
      new Promise((r) => this.child.on("exit", r)),
      new Promise((r) => setTimeout(r, 3000)),
    ]);
    if (this.child.exitCode === null) this.child.kill("SIGKILL");
  }
}

const workRoot = mkdtempSync(join(tmpdir(), "task807-"));
log("setup", { workRoot, cli: CLI, sdkServer: SDK_SERVER, mcpServer: MCP_SERVER, codeMode: CODEMODE, svcExample: SVC_EXAMPLE, evalProbe: EVAL_PROBE });

// ---- staging: identical pre-state on every copy (declared setup) ----
const staged = join(workRoot, "staged");
cpSync(join(here, "sdk/project"), staged, { recursive: true });
function stagedOk(argv, label) {
  const r = runSync(CLI, argv);
  if (r.status !== 0) fail(`staging ${label} failed: ${(r.stdout + r.stderr).slice(0, 300)}`);
  return r.json;
}
const SP = ["--project-dir", staged];
stagedOk(["asset-create", ...SP, "--logical-path", ASSET, "--role", "level"], "asset-create");
stagedOk(["asset-create-tile-layer", ...SP, "--logical-path", ASSET, "--layer-id", LAYER, "--name", "Ground", "--tileset-id", TILESET], "create-tile-layer");
stagedOk(["logic-create", ...SP, "--logical-path", GRAPH], "logic-create");

function freshCopy(name) {
  const dir = join(workRoot, name);
  cpSync(staged, dir, { recursive: true });
  return dir;
}
function treeHashes(dir, skip = []) {
  const out = {};
  const walk = (d, rel) => {
    for (const e of readdirSync(d).sort()) {
      const p = join(d, e), r = rel ? `${rel}/${e}` : e;
      if (skip.includes(r)) continue;
      if (statSync(p).isDirectory()) walk(p, r);
      else out[r] = sha256(readFileSync(p));
    }
  };
  walk(dir, "");
  return out;
}
const stagedHashes = treeHashes(staged);
log("staged", { files: Object.keys(stagedHashes).length, sha256: Object.fromEntries(Object.entries(stagedHashes).map(([k, v]) => [k, shortRev(v)])) });

// ---- independent read: plain disk, no lane involved ----
function independentRead(dir) {
  const assetPath = join(dir, "assets/levels/nivel807.asset.json");
  const graphPath = join(dir, "logic_graphs/logic/movimiento807.logic.json");
  const scenePath = join(dir, "scenes/el-despertar.scene.json");
  const asset = JSON.parse(readFileSync(assetPath, "utf8"));
  const graph = JSON.parse(readFileSync(graphPath, "utf8"));
  const scene = JSON.parse(readFileSync(scenePath, "utf8"));
  const layer = (asset.layers ?? []).find((l) => l.id === LAYER);
  const cell = layer?.grid?.[`${CELL.x},${CELL.y}`] ?? null;
  const actor = scene.entities.find((e) => e.id === ACTOR);
  const binding = actor?.components?.find((c) => c.type_id === "editor.LogicBinding")?.values ?? null;
  return {
    cell,
    layerId: layer?.id ?? null,
    tilesetId: layer?.tileset_id ?? null,
    graphNodes: (graph.nodes ?? []).map((n) => ({ id: n.node_id, type: n.node_type_id, role: n.role, fields: n.field_values })).sort((a, b) => a.id.localeCompare(b.id)),
    graphEdges: (graph.edges ?? []).map((e) => `${e.from_node}.${e.from_port}->${e.to_node}.${e.to_port}`).sort(),
    binding,
    hashes: {
      asset: sha256(readFileSync(assetPath)),
      graph: sha256(readFileSync(graphPath)),
      scene: sha256(readFileSync(scenePath)),
    },
  };
}

/** Find a revision (64-hex sha256) in a lane envelope, shallow-first. */
function revOf(value, depth = 0) {
  if (value == null || depth > 4) return null;
  if (typeof value === "string" && /^[0-9a-f]{64}$/.test(value)) return value;
  if (Array.isArray(value)) {
    for (const v of value) { const r = revOf(v, depth + 1); if (r) return r; }
    return null;
  }
  if (typeof value === "object") {
    if (typeof value.revision === "string") return value.revision;
    for (const v of Object.values(value)) { const r = revOf(v, depth + 1); if (r) return r; }
  }
  return null;
}
const diskRev = (dir, rel) => sha256(readFileSync(join(dir, rel)));
const STORE = {
  asset: "assets/levels/nivel807.asset.json",
  graph: "logic_graphs/logic/movimiento807.logic.json",
  scene: SCENE,
};

class LaneRun {
  constructor(lane) {
    this.lane = lane;
    this.ops = [];
    this.trips = 0;
    this.bytes = 0;
    this.failed = null;
  }
  op(name, ms, bytes, extra = {}) {
    this.ops.push({ op: name, ms, bytes, ...extra });
    this.bytes += bytes;
  }
  fail(message) { this.failed = message.slice(0, 400); }
  summary(roundLabel) {
    return {
      lane: this.lane,
      round: roundLabel,
      status: this.failed ? "FAIL" : "PASS",
      ops: this.ops.length,
      trips: this.trips,
      bytes: this.bytes,
      ms: this.ops.reduce((a, o) => a + o.ms, 0),
      opNames: this.ops.map((o) => o.op),
      ...(this.failed ? { failure: this.failed } : {}),
    };
  }
}

function cliArgv(dir, kind, rev) {
  const P = ["--project-dir", dir];
  const exp = rev ? ["--expected-revision", rev] : [];
  switch (kind) {
    case "asset.open": return ["asset-open", ...P, "--logical-path", ASSET];
    case "asset.paint_tile": return ["asset-paint-tile", ...P, "--logical-path", ASSET, "--layer-id", LAYER, "--x", String(CELL.x), "--y", String(CELL.y), "--tileset-id", TILESET, "--local-index", String(CELL.localIndex), ...exp];
    case "logic.open": return ["logic-open", ...P, "--logical-path", GRAPH];
    case "logic.add_node.sensor": return ["logic-add-node", ...P, "--logical-path", GRAPH, "--node-id", SENSOR.nodeId, "--node-type-id", SENSOR.type, "--field-values", JSON.stringify(SENSOR.fields), ...exp];
    case "logic.add_node.actuator": return ["logic-add-node", ...P, "--logical-path", GRAPH, "--node-id", ACTUATOR.nodeId, "--node-type-id", ACTUATOR.type, "--field-values", JSON.stringify(ACTUATOR.fields), ...exp];
    case "logic.connect": return ["logic-connect", ...P, "--logical-path", GRAPH, "--from-node", SENSOR.nodeId, "--from-port", "pressed", "--to-node", ACTUATOR.nodeId, "--to-port", "trigger", ...exp];
    case "logic.validate": return ["logic-validate", ...P, "--logical-path", GRAPH];
    case "scene.get": return ["get", ...P, "--path", SCENE];
    case "logic.bind": return ["logic-bind", ...P, "--path", SCENE, "--entity-id", ACTOR, "--logical-path", GRAPH, ...exp];
    default: throw new Error(`unknown op ${kind}`);
  }
}

const SEQUENCE = [
  "asset.open", "asset.paint_tile", "logic.open",
  "logic.add_node.sensor", "logic.add_node.actuator", "logic.connect",
  "logic.validate", "scene.get", "logic.bind",
  "asset.open", "scene.get", // reveal reads: modified objects named again
];
const REV_STORE = {
  "asset.open": "asset", "asset.paint_tile": "asset",
  "logic.open": "graph", "logic.add_node.sensor": "graph",
  "logic.add_node.actuator": "graph", "logic.connect": "graph",
  "scene.get": "scene", "logic.bind": "scene",
};

async function runCliLane(dir) {
  const run = new LaneRun("cli");
  const revs = {};
  for (const kind of SEQUENCE) {
    const store = REV_STORE[kind];
    const rev = store && kind !== "asset.open" && kind !== "logic.open" && kind !== "scene.get" && kind !== "logic.validate"
      ? (revs[store] ?? diskRev(dir, STORE[store]))
      : undefined;
    const argv = cliArgv(dir, kind, rev);
    const r = runSync(CLI, argv);
    run.trips += 1;
    const found = revOf(r.json);
    if (store && found) revs[store] = found;
    run.op(kind, r.ms, r.bytes, { exit: r.status });
    if (r.status !== 0) { run.fail(`${kind} exit ${r.status}: ${(r.stdout + r.stderr).trim().slice(0, 300)}`); break; }
    if (kind === "logic.validate") run.op("logic.validate.issues", 0, 0, { issues: (r.json?.issues ?? []).length });
  }
  return run;
}

async function runSdkLane(dir, client) {
  const run = new LaneRun("sdk");
  const revs = {};
  for (const kind of SEQUENCE) {
    const store = REV_STORE[kind];
    const rev = store && kind !== "asset.open" && kind !== "logic.open" && kind !== "scene.get" && kind !== "logic.validate"
      ? (revs[store] ?? diskRev(dir, STORE[store]))
      : undefined;
    const argv = cliArgv(dir, kind, rev);
    const t0 = Date.now();
    const resp = await client.call({ args: argv });
    const ms = Date.now() - t0;
    run.trips += 1;
    run.bytes += 0; // client.bytes accumulates wire bytes globally; per-op below
    let env = null;
    try { env = JSON.parse((resp.stdout ?? "").trim().split("\n").filter(Boolean).pop() ?? "null"); } catch { /* keep null */ }
    const found = revOf(env);
    if (store && found) revs[store] = found;
    run.op(kind, ms, Buffer.byteLength(JSON.stringify({ args: argv })) + Buffer.byteLength(resp.stdout ?? ""), { exit: resp.exit_code });
    if (resp.exit_code !== 0 || resp.ok !== true) { run.fail(`${kind} exit ${resp.exit_code}: ${(resp.stdout + resp.stderr).trim().slice(0, 300)}`); break; }
    if (kind === "logic.validate") run.op("logic.validate.issues", 0, 0, { issues: (env?.issues ?? []).length });
  }
  run.bytes = client.bytes;
  return run;
}

const MCP_ARGS = (kind, rev) => {
  const exp = rev ? { expected_revision: rev } : {};
  switch (kind) {
    case "asset.open": return ["asset.open", { logical_path: ASSET }];
    case "asset.paint_tile": return ["asset.paint_tile", { logical_path: ASSET, layer_id: LAYER, x: CELL.x, y: CELL.y, tileset_id: TILESET, local_index: CELL.localIndex, ...exp }];
    case "logic.open": return ["logic.open", { logical_path: GRAPH }];
    case "logic.add_node.sensor": return ["logic.add_node", { logical_path: GRAPH, node_id: SENSOR.nodeId, node_type_id: SENSOR.type, field_values: SENSOR.fields, ...exp }];
    case "logic.add_node.actuator": return ["logic.add_node", { logical_path: GRAPH, node_id: ACTUATOR.nodeId, node_type_id: ACTUATOR.type, field_values: ACTUATOR.fields, ...exp }];
    case "logic.connect": return ["logic.connect", { logical_path: GRAPH, from_node: SENSOR.nodeId, from_port: "pressed", to_node: ACTUATOR.nodeId, to_port: "trigger", ...exp }];
    case "logic.validate": return ["logic.validate", { logical_path: GRAPH }];
    case "scene.get": return ["scene.get", { path: SCENE }];
    case "logic.bind": return ["logic.bind", { path: SCENE, entity_id: ACTOR, logical_path: GRAPH, ...exp }];
    default: throw new Error(`unknown op ${kind}`);
  }
};

async function runMcpLane(dir, client) {
  const run = new LaneRun("mcp");
  const revs = {};
  for (const kind of SEQUENCE) {
    const store = REV_STORE[kind];
    const rev = store && kind !== "asset.open" && kind !== "logic.open" && kind !== "scene.get" && kind !== "logic.validate"
      ? (revs[store] ?? diskRev(dir, STORE[store]))
      : undefined;
    const [tool, args] = MCP_ARGS(kind, rev);
    const t0 = Date.now();
    const r = await client.callTool(tool, args);
    const ms = Date.now() - t0;
    run.trips += 1;
    run.op(kind, ms, Buffer.byteLength(JSON.stringify({ tool, args })), { error: r.error ? JSON.stringify(r.error).slice(0, 120) : null });
    if (r.error) { run.fail(`${kind}: ${JSON.stringify(r.error).slice(0, 300)}`); break; }
    const found = revOf(r.structured);
    if (store && found) revs[store] = found;
    if (kind === "logic.validate") run.op("logic.validate.issues", 0, 0, { issues: (r.structured?.issues ?? []).length });
  }
  run.bytes = client.bytes;
  return run;
}

function runRustServiceLane(dir) {
  const run = new LaneRun("rust-service");
  const r = runSync(SVC_EXAMPLE, ["--project-dir", dir]);
  run.trips = 0; // in-process service calls: no transport, by construction
  for (const line of (r.stdout ?? "").split("\n").filter((l) => l.startsWith("TASK807SVC[op]"))) {
    const data = JSON.parse(line.slice("TASK807SVC[op] ".length));
    run.op(data.op, data.ms ?? 0, 0, { revision: shortRev(data.revision) });
  }
  run.bytes = Buffer.byteLength(r.stdout ?? "");
  if (r.status !== 0) run.fail(`task807_service exit ${r.status}: ${(r.stdout + r.stderr).trim().slice(-300)}`);
  return run;
}

function runCodeModePlanLane(dir) {
  const run = new LaneRun("codemode");
  const plan = {
    version: 1,
    steps: [
      { id: "a0", tool: "asset.open", args: { logical_path: ASSET } },
      { id: "a1", tool: "asset.paint_tile", args: { logical_path: ASSET, layer_id: LAYER, x: CELL.x, y: CELL.y, tileset_id: TILESET, local_index: CELL.localIndex, expected_revision: "$a0.revision" } },
      { id: "g0", tool: "logic.open", args: { logical_path: GRAPH } },
      { id: "g1", tool: "logic.add_node", args: { logical_path: GRAPH, node_id: SENSOR.nodeId, node_type_id: SENSOR.type, field_values: SENSOR.fields, expected_revision: "$g0.revision" } },
      { id: "g2", tool: "logic.add_node", args: { logical_path: GRAPH, node_id: ACTUATOR.nodeId, node_type_id: ACTUATOR.type, field_values: ACTUATOR.fields, expected_revision: "$g1.revision" } },
      { id: "g3", tool: "logic.connect", args: { logical_path: GRAPH, from_node: SENSOR.nodeId, from_port: "pressed", to_node: ACTUATOR.nodeId, to_port: "trigger", expected_revision: "$g2.revision" } },
      { id: "g4", tool: "logic.validate", args: { logical_path: GRAPH } },
      { id: "s0", tool: "scene.get", args: { path: SCENE } },
      { id: "s1", tool: "logic.bind", args: { path: SCENE, entity_id: ACTOR, logical_path: GRAPH, expected_revision: "$s0.revision" } },
      { id: "a2", tool: "asset.open", args: { logical_path: ASSET } },
      { id: "s2", tool: "scene.get", args: { path: SCENE } },
    ],
  };
  const planPath = join(dir, "task807.plan.json");
  writeFileSync(planPath, JSON.stringify(plan));
  // Default catalog-derived allowlist (reads) + explicit external-
  // write opt-in for asset.paint_tile / logic.bind (TASK-305).
  // Naming --allow-tool would REPLACE the default list wholesale.
  const r = runSync(CODEMODE, [
    "--project-dir", dir, "--plan", planPath, "--allow-external-write",
  ]);
  let report = null;
  try { report = JSON.parse((r.stdout ?? "").trim().split("\n").filter(Boolean).pop() ?? "null"); } catch { /* recorded below */ }
  run.trips = report?.mcp_calls ?? 1; // internal bridge calls (one host invocation)
  run.op("codemode.plan", r.ms, r.bytes, {
    exit: r.status,
    outcome: report?.outcome ?? null,
    mcp_calls: report?.mcp_calls ?? null,
    duration_ms: report?.duration_ms ?? null,
  });
  if (r.status !== 0) run.fail(`editor-code-mode --plan exit ${r.status}: ${(r.stdout + r.stderr).trim().slice(0, 400)}`);
  return { run, stdout: r.stdout, stderr: r.stderr };
}

function probeCodeModeProgram(dir) {
  // --program needs a reachable OpenSandbox provider. Without env,
  // the binary must reject fail-closed (provider_unavailable):
  // that is a declared NOT_RUN for the sandboxed sub-lane, probed
  // here verbatim instead of assumed.
  const programPath = join(dir, "probe807.program.mjs");
  writeFileSync(programPath, "const r = await mcp.call('scene.get', { path: 'scenes/el-despertar.scene.json' });\nconsole.log(JSON.stringify(r).slice(0, 120));\n");
  const r = runSync(CODEMODE, ["--project-dir", dir, "--program", programPath], 60_000);
  const text = `${r.stdout}\n${r.stderr}`;
  const unavailable = /provider_unavailable|opensandbox/i.test(text);
  return {
    status: unavailable ? "NOT_RUN" : "UNEXPECTED",
    exit: r.status,
    ms: r.ms,
    cause: unavailable ? "OpenSandbox provider unreachable (no EDITOR_CODEMODE_OPENSANDBOX_URL on this machine); fail-closed rejection observed" : text.trim().slice(0, 300),
  };
}

// ---- lane execution: cold round then hot round per lane ----
const laneSummaries = [];
const laneCopies = {}; // lane -> {cold, hot} dirs (executed lanes only)
const laneFailures = [];

async function execLane(lane, fn) {
  try {
    const run = await fn();
    laneSummaries.push(run.summary("cold"));
    if (run.failed) laneFailures.push(`${lane}:cold ${run.failed}`);
    return run;
  } catch (e) {
    laneFailures.push(`${lane}:cold threw ${String(e).slice(0, 300)}`);
    return null;
  }
}

if (want("rust-service")) {
  laneCopies["rust-service"] = { cold: freshCopy("svc-cold"), hot: freshCopy("svc-hot") };
  const cold = await execLane("rust-service", () => runRustServiceLane(laneCopies["rust-service"].cold));
  if (cold) { const hot = runRustServiceLane(laneCopies["rust-service"].hot); laneSummaries.push(hot.summary("hot")); if (hot.failed) laneFailures.push(`rust-service:hot ${hot.failed}`); }
}
if (want("cli")) {
  laneCopies.cli = { cold: freshCopy("cli-cold"), hot: freshCopy("cli-hot") };
  const cold = await execLane("cli", () => runCliLane(laneCopies.cli.cold));
  if (cold) { const hot = await runCliLane(laneCopies.cli.hot); laneSummaries.push(hot.summary("hot")); if (hot.failed) laneFailures.push(`cli:hot ${hot.failed}`); }
}
let sdkClient = null;
if (want("sdk")) {
  laneCopies.sdk = { cold: freshCopy("sdk-cold"), hot: freshCopy("sdk-hot") };
  sdkClient = new NdjsonClient(SDK_SERVER, []); // per-request --project-dir in args
  try {
    const b0 = sdkClient.bytes;
    const cold = await execLane("sdk", async () => { const r = await runSdkLane(laneCopies.sdk.cold, sdkClient); r.bytes = sdkClient.bytes - b0; return r; });
    if (cold) {
      const b1 = sdkClient.bytes;
      const hot = await runSdkLane(laneCopies.sdk.hot, sdkClient);
      hot.bytes = sdkClient.bytes - b1;
      laneSummaries.push(hot.summary("hot"));
      if (hot.failed) laneFailures.push(`sdk:hot ${hot.failed}`);
    }
  } finally {
    await sdkClient.close();
    sdkClient = null;
  }
}
if (want("mcp")) {
  laneCopies.mcp = { cold: freshCopy("mcp-cold"), hot: freshCopy("mcp-hot") };
  for (const round of ["cold", "hot"]) {
    const dir = laneCopies.mcp[round];
    const client = new McpClient(MCP_SERVER, ["--project-dir", dir]);
    try {
      await client.handshake();
      const run = await runMcpLane(dir, client);
      laneSummaries.push(run.summary(round));
      if (run.failed) laneFailures.push(`mcp:${round} ${run.failed}`);
    } catch (e) {
      laneFailures.push(`mcp:${round} threw ${String(e).slice(0, 300)}`);
    } finally {
      await client.close();
    }
  }
}
let codeModeProgramProbe = null;
if (want("codemode")) {
  laneCopies.codemode = { cold: freshCopy("cm-cold"), hot: freshCopy("cm-hot") };
  const cold = await execLane("codemode", () => runCodeModePlanLane(laneCopies.codemode.cold).run);
  if (cold) {
    const hot = runCodeModePlanLane(laneCopies.codemode.hot).run;
    laneSummaries.push(hot.summary("hot"));
    if (hot.failed) laneFailures.push(`codemode:hot ${hot.failed}`);
  }
  codeModeProgramProbe = probeCodeModeProgram(laneCopies.codemode.cold);
  log("codemode.program", codeModeProgramProbe);
}
for (const s of laneSummaries) log("lane", s);

// ---- independent read + cross-lane comparison (AC1/AC2) ----
const reads = {};
for (const [lane, copies] of Object.entries(laneCopies)) {
  reads[lane] = { cold: independentRead(copies.cold), hot: independentRead(copies.hot) };
}
const executedLanes = Object.keys(reads);
const expectedNodes = [
  { id: ACTUATOR.nodeId, type: ACTUATOR.type, role: "actuator", fields: ACTUATOR.fields },
  { id: SENSOR.nodeId, type: SENSOR.type, role: "sensor", fields: SENSOR.fields },
];
const expectedEdges = [`${SENSOR.nodeId}.pressed->${ACTUATOR.nodeId}.trigger`];
for (const lane of executedLanes) {
  const r = reads[lane].cold;
  check(r.cell?.local_index === CELL.localIndex && r.cell?.tileset_id === TILESET, `${lane} cell (2,0) painted`, { cell: r.cell });
  check(JSON.stringify(r.graphNodes) === JSON.stringify(expectedNodes), `${lane} graph nodes`, { nodes: r.graphNodes.map((n) => n.id) });
  check(JSON.stringify(r.graphEdges) === JSON.stringify(expectedEdges), `${lane} graph edges`, { edges: r.graphEdges });
  check(r.binding?.version === 1 && typeof r.binding?.asset_id === "string", `${lane} binding on ${ACTOR}`, { binding: r.binding });
  check(JSON.stringify(reads[lane].hot.hashes) === JSON.stringify(r.hashes), `${lane} hot copy hashes == cold copy hashes`);
}
if (executedLanes.length > 1) {
  const [first, ...rest] = executedLanes;
  for (const lane of rest) {
    check(
      JSON.stringify(reads[lane].cold.hashes) === JSON.stringify(reads[first].cold.hashes),
      `cross-lane byte-identical stored docs: ${lane} == ${first}`,
      { [lane]: Object.fromEntries(Object.entries(reads[lane].cold.hashes).map(([k, v]) => [k, shortRev(v)])), [first]: Object.fromEntries(Object.entries(reads[first].cold.hashes).map(([k, v]) => [k, shortRev(v)])) },
    );
  }
  log("compare.revisions", Object.fromEntries(executedLanes.map((l) => [l, Object.fromEntries(Object.entries(reads[l].cold.hashes).map(([k, v]) => [k, shortRev(v)]))])));
}

// ---- replay first effect (SDK runtime playback, per edited copy) ----
async function runtimeTrace(dir, ticks = 8) {
  const client = new NdjsonClient(SDK_SERVER, ["--project-dir", dir]);
  try {
    const launch = await client.call({ method: "runtime.launch", params: { path: SCENE } });
    if (launch.error) return { error: launch.error };
    const sid = launch.result.session_id;
    const grab = async () => {
      const r = await client.call({ method: "runtime.inspect", params: { session_id: sid } });
      const snap = r.result?.snapshot ?? r.result;
      return Object.fromEntries((snap.entities ?? []).map((e) => [e.name, e.translation]));
    };
    const trace = [await grab()];
    for (let t = 0; t < ticks; t++) {
      const s = await client.call({ method: "runtime.step", params: { session_id: sid, ticks: 1, input: { right: true } } });
      if (s.error) { trace.push({ error: s.error.code ?? JSON.stringify(s.error).slice(0, 120) }); break; }
      trace.push(await grab());
    }
    return { trace, revision: launch.result.revision ?? null };
  } finally {
    await client.close();
  }
}

const baselineDir = freshCopy("baseline");
const baseline = await runtimeTrace(baselineDir);
log("replay.baseline", { ticks: baseline.trace?.length ?? 0, error: baseline.error ?? null });
for (const lane of executedLanes) {
  const dir = laneCopies[lane].cold;
  const got = await runtimeTrace(dir);
  let divergence = null;
  if (got.trace && baseline.trace) {
    for (let t = 0; t < Math.min(got.trace.length, baseline.trace.length); t++) {
      if (JSON.stringify(got.trace[t]) !== JSON.stringify(baseline.trace[t])) { divergence = t; break; }
    }
  }
  const ev = runSync(EVAL_PROBE, [join(dir, STORE.graph)]);
  let evalData = null;
  try { evalData = JSON.parse((ev.stdout ?? "").trim().split("\n").filter(Boolean).pop().replace("TASK807EVAL ", "")); } catch { /* recorded below */ }
  log("replay.first_effect", {
    lane,
    divergenceTickVsBaseline: divergence,
    traceError: got.error ?? baseline.error ?? null,
    evaluator: evalData ?? { exit: ev.status, stdout: (ev.stdout + ev.stderr).trim().slice(0, 300) },
  });
  check(evalData?.held_velocity_x === 220, `${lane} evaluator first effect: held ArrowRight decides velocity_x=220`, { idle: evalData?.idle_velocity_x });
  check(evalData?.idle_velocity_x === 0, `${lane} evaluator idle: no key decides velocity_x=0`);
}

// ---- batch vs step-by-step (SDK runtime, one edited copy) ----
if (want("sdk") && laneCopies.sdk) {
  const dir = laneCopies.sdk.hot;
  const client = new NdjsonClient(SDK_SERVER, ["--project-dir", dir]);
  try {
    const positions = async (sid) => {
      const r = await client.call({ method: "runtime.inspect", params: { session_id: sid } });
      const snap = r.result?.snapshot ?? r.result;
      return Object.fromEntries((snap.entities ?? []).map((e) => [e.name, e.translation]));
    };
    const l1 = await client.call({ method: "runtime.launch", params: { path: SCENE } });
    const t0 = Date.now();
    for (let i = 0; i < 8; i++) await client.call({ method: "runtime.step", params: { session_id: l1.result.session_id, ticks: 1, input: { right: true } } });
    const stepMs = Date.now() - t0;
    const stepFinal = await positions(l1.result.session_id);
    const l2 = await client.call({ method: "runtime.launch", params: { path: SCENE } });
    const t1 = Date.now();
    const batch = await client.call({
      method: "runtime.batch",
      params: {
        session_id: l2.result.session_id,
        ops: Array.from({ length: 8 }, () => ({ method: "runtime.step", params: { ticks: 1, input: { right: true } } })),
      },
    });
    const batchMs = Date.now() - t1;
    const batchFinal = await positions(l2.result.session_id);
    log("batch_vs_step", { stepTrips: 8, stepMs, batchTrips: 1, batchMs, batchError: batch.error ?? null, equal: JSON.stringify(stepFinal) === JSON.stringify(batchFinal) });
    check(!batch.error, "runtime.batch of 8 steps accepted");
    check(JSON.stringify(stepFinal) === JSON.stringify(batchFinal), "batch final state == step-by-step final state");
  } finally {
    await client.close();
  }
}

// ---- AC3 probes ----
if (want("sdk")) {
  const dir = freshCopy("ac3");
  const client = new NdjsonClient(SDK_SERVER, ["--project-dir", dir]);
  try {
    const sceneBefore = readFileSync(join(dir, SCENE));
    const launch = await client.call({ method: "runtime.launch", params: { path: SCENE } });
    const sid = launch.result.session_id;
    const rev0 = launch.result.revision;
    await client.call({ method: "runtime.step", params: { session_id: sid, ticks: 1, input: { right: true } } });
    const stale = await client.call({ method: "runtime.step", params: { session_id: sid, ticks: 1, input: { right: true }, expected_revision: rev0 } });
    const inspAfterStale = await client.call({ method: "runtime.inspect", params: { session_id: sid } });
    const tickOfInspect = (r) => r.result?.call_cost?.ticks_executed ?? r.result?.snapshot?.call_cost?.ticks_executed ?? r.result?.tick ?? r.result?.snapshot?.tick ?? null;
    log("ac3.stale_revision", { expected: rev0, refused: stale.error?.code ?? null, message: stale.error?.message?.slice(0, 160) ?? null, ticksAfter: tickOfInspect(inspAfterStale) });
    check(stale.error?.code === "revision_conflict", "stale session revision refused typed (revision_conflict)");
    const closed = await client.call({ method: "runtime.close", params: { session_id: sid } });
    const afterClose = await client.call({ method: "runtime.inspect", params: { session_id: sid } });
    log("ac3.closed_session", { closeError: closed.error?.code ?? null, inspectAfterClose: afterClose.error?.code ?? (afterClose.error ? JSON.stringify(afterClose.error).slice(0, 160) : "responded") });
    check(!!afterClose.error, "closed session refuses further calls");
    check(readFileSync(join(dir, SCENE)).equals(sceneBefore), "expired/closed session probes left the stored scene byte-identical");

    // Cancellation of a long run mid-flight.
    const l2 = await client.call({ method: "runtime.launch", params: { path: SCENE } });
    const sid2 = l2.result.session_id;
    const runPromise = client.call({ method: "runtime.run", params: { session_id: sid2, ticks: 60000, input: { right: true } } });
    await new Promise((r) => setTimeout(r, 250));
    const cancelSent = Date.now();
    const cancelResp = await client.call({ method: "runtime.cancel", params: { session_id: sid2 } });
    const runResp = await runPromise;
    const ticksExecuted = runResp.result?.ticks_executed ?? runResp.result?.tick ?? null;
    const insp1 = await client.call({ method: "runtime.inspect", params: { session_id: sid2 } });
    await new Promise((r) => setTimeout(r, 300));
    const insp2 = await client.call({ method: "runtime.inspect", params: { session_id: sid2 } });
    const tickOf = tickOfInspect;
    log("ac3.cancel_run", {
      cancelError: cancelResp.error?.code ?? null,
      runError: runResp.error?.code ?? null,
      ticksExecuted,
      tickAfterCancel1: tickOf(insp1), tickAfterCancel2: tickOf(insp2),
      msToCancelAck: Date.now() - cancelSent,
      runResultKeys: runResp.result ? Object.keys(runResp.result) : null,
    });
    check(tickOf(insp1) !== null && tickOf(insp1) === tickOf(insp2), "cancelled run quiesces: tick stable across inspections");
    check(tickOf(insp1) < 60000, "cancelled run did not execute the full requested advance", { tick: tickOf(insp1) });
    check(readFileSync(join(dir, SCENE)).equals(sceneBefore), "cancellation left the stored scene byte-identical");
  } finally {
    await client.close();
  }
}

// ---- FixedUpdate static evidence (AC3) ----
{
  const playWindow = readFileSync(join(repoRoot, "crates/editor-bevy/src/bin/play-window.rs"), "utf8");
  const systems = [];
  const re = /add_systems\(\s*FixedUpdate,\s*([A-Za-z0-9_.]+)/g;
  let m;
  while ((m = re.exec(playWindow)) !== null) systems.push(m[1]);
  const fixedIncludesGameplay = playWindow.includes("add_gameplay_systems_in(") && /add_gameplay_systems_in\(\s*app,\s*FixedUpdate/.test(playWindow);
  const dispatch = systems.filter((s) => /dispatch|apply_command|processor|scene_cli/i.test(s));
  log("ac3.fixedupdate", { fixedUpdateSystems: systems, sharedGameplayInFixedUpdate: fixedIncludesGameplay, agentDispatchSystems: dispatch });
  check(fixedIncludesGameplay, "FixedUpdate hosts the shared gameplay step (play-window)");
  check(dispatch.length === 0, "no agent-operation dispatch system is registered in FixedUpdate");
  const bins = ["editor-scene-cli.rs", "editor-sdk-server.rs", "editor-mcp-server.rs"];
  const callSites = bins.map((b) => {
    const src = readFileSync(join(repoRoot, "crates/editor-bevy/src/bin", b), "utf8");
    const line = src.split("\n").findIndex((l) => l.includes("scene_cli::execute"));
    return { bin: b, line: line + 1 };
  });
  log("ac3.dispatch_callsites", callSites);
  check(callSites.every((c) => c.line > 0), "native lanes dispatch via plain scene_cli::execute calls in their own processes");
}

// ---- browser lanes: evidence artifacts or declared NOT_RUN ----
// Evidence schema: {status: "PASS"|"PARTIAL", runs: [{config, test,
// result, seconds, note}], composed_journey: "..."} produced by the
// focal Playwright runs (see comparativa-807.md). Following the
// TASK-619 precedent, a browser lane executed as PARTIAL is declared
// in the summary and does not flip the verdict; an unreadable
// artifact is a failure. Absent artifact = NOT_RUN with cause.
const browserLanes = {};
function browserLane(lane, envName, cause) {
  const p = process.env[envName];
  if (p && existsSync(p)) {
    try {
      const ev = JSON.parse(readFileSync(p, "utf8"));
      const status = ev.status ?? "RECORDED";
      browserLanes[lane] = { status, runs: ev.runs ?? [], composed_journey: ev.composed_journey ?? null };
      log(lane, { status, ...ev });
      if (status !== "PASS" && status !== "PARTIAL") return `${lane} evidence status ${status}`;
      return null;
    } catch (e) {
      return `${lane} evidence unreadable: ${String(e).slice(0, 160)}`;
    }
  }
  browserLanes[lane] = { status: "NOT_RUN", cause };
  log(lane, { status: "NOT_RUN", cause });
  return null;
}
const guiFail = browserLane("gui", "TASK807_GUI_EVIDENCE", "no GUI evidence artifact produced in this run; see comparativa-807.md");
const webmcpFail = browserLane("webmcp", "TASK807_WEBMCP_EVIDENCE", "no WebMCP evidence artifact produced in this run; see comparativa-807.md");
if (guiFail) laneFailures.push(guiFail);
if (webmcpFail) laneFailures.push(webmcpFail);
if (codeModeProgramProbe && codeModeProgramProbe.status === "UNEXPECTED") laneFailures.push(`codemode.program probe UNEXPECTED: ${codeModeProgramProbe.cause}`);

// ---- summary ----
const verdict = laneFailures.length === 0 ? "PASS" : "FAIL";
log("summary", {
  verdict,
  lanes: laneSummaries,
  browser: browserLanes,
  codemodeProgram: codeModeProgramProbe,
  tokens: "NOT_RUN (no LLM in this loop; bytes are the declared proxy, TASK-195)",
  kept: keepCopies ? workRoot : null,
  failures: laneFailures,
});
if (!keepCopies) rmSync(workRoot, { recursive: true, force: true });
process.exit(verdict === "PASS" ? 0 : 1);


