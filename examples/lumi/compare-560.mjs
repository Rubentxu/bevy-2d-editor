#!/usr/bin/env node
/**
 * TASK-560 [LUMI-06] — repeat ONE LUMI edit over three routes and
 * compare cost on equivalent work:
 *
 *   edit: semilla_3 editor.Transform2D.translation.x  120 -> 160
 *   (same scalar field edit via component.set_field on every route;
 *   x=160,y=40 stays on Lumi's post-jump path so the level remains
 *   winnable). Plus a negative-value probe (semilla_1 x=-120 then
 *   revert) that exposes the argv-vs-JSON cost/capability split.
 *
 * Routes (each on its OWN byte-identical temp copy of
 * examples/lumi/sdk/project; the versioned artifact is never edited):
 *   sdk       EditorSdk over the persistent transport
 *             (editor-sdk-server, TASK-194/558 baseline)
 *   mcp       EditorSdk over the MCP transport
 *             (editor-mcp-server over stdio, TASK-176/195)
 *   codemode  program examples/lumi/codemode-move-semilla-560.js
 *             inside OpenSandbox via editor-code-mode (TASK-189).
 *             Real provider only: EDITOR_CODEMODE_OPENSANDBOX_URL /
 *             EDITOR_CODEMODE_OPENSANDBOX_API_KEY from the env. No
 *             env -> one fail-closed probe run, route = NOT_RUN.
 *
 * Per route: operation count + per-op ms, response/payload bytes
 * (declared proxies, see each transport), wall time, resulting
 * revision; then read-back of the field and a play-scene WIN on the
 * edited copy (shared external verifier). A stale-revision probe
 * per route must be refused without overwriting (AC2). Discovery
 * is recorded without asserting any global tool count (AC1).
 * Tokens are NOT_RUN on every route: no LLM is in this loop and no
 * real token counter exists here.
 *
 * Usage (repo root; build first with bld rust):
 *   bld rust cargo build -p editor-bevy --bin editor-sdk-server \
 *     --bin editor-mcp-server --bin editor-scene-cli --bin play-scene
 *   bld rust cargo build -p editor-application --bin editor-code-mode
 *   node examples/lumi/compare-560.mjs [--keep-copies]
 * Exit 0 = SDK+MCP routes PASS and Code Mode PASS-or-declared-NOT_RUN.
 */
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { cpSync, existsSync, mkdtempSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../..");
const keepCopies = process.argv.includes("--keep-copies");
const SCENE_PATH = "scenes/el-despertar.scene.json";
const ENTITY_ID = "semilla_3";
const TYPE_ID = "editor.Transform2D";
const FIELD_PATH = "translation.x";
const FROM_X = 120;
const TO_X = 160;
const WIN_TOKENS = `${Array.from({ length: 12 }, () => "R").join(",")},RJ,${Array.from({ length: 18 }, () => "R").join(",")}`;

const sdkDist = join(repoRoot, "frontend/src/sdk/dist");
const { EditorSdk } = await import(join(sdkDist, "index.js"));
const { createNodePersistentTransport } = await import(
  join(sdkDist, "persistent-transport.js")
);
const { createNodeMcpTransport } = await import(join(sdkDist, "mcp-transport.js"));

const sha256 = (b) => createHash("sha256").update(b).digest("hex");
const log = (name, data) => console.log(`TASK560[${name}] ` + JSON.stringify(data));
function fail(message) { log("FAIL", { message }); process.exit(1); }
function check(cond, label) {
  if (!cond) fail(`ASSERT FAILED: ${label}`);
  log("PASS", { label });
}
function locateBin(name, envName) {
  if (process.env[envName]) return resolve(process.env[envName]);
  for (const p of ["debug", "release"]) {
    const c = join(repoRoot, "target", p, name);
    if (existsSync(c)) return c;
  }
  fail(`${name} not found; build with bld rust or set ${envName}`);
}
const sdkServer = locateBin("editor-sdk-server", "EDITOR_SDK_SERVER");
const mcpServer = locateBin("editor-mcp-server", "EDITOR_MCP_SERVER");
const codeModeBin = locateBin("editor-code-mode", "EDITOR_CODE_MODE");
const playScene = locateBin("play-scene", "PLAY_SCENE");

const workRoot = mkdtempSync(join(tmpdir(), "task560-"));
const srcProject = join(here, "sdk/project");
log("setup", { workRoot, sdkServer, mcpServer, codeModeBin, playScene });
const copies = {};
for (const route of ["sdk", "mcp", "codemode"]) {
  const dir = join(workRoot, route);
  cpSync(srcProject, dir, { recursive: true });
  copies[route] = dir;
}
const origHash = sha256(readFileSync(join(srcProject, SCENE_PATH)));
for (const [route, dir] of Object.entries(copies)) {
  check(sha256(readFileSync(join(dir, SCENE_PATH))) === origHash,
    `copy ${route} byte-identical to versioned scene (sha256 ${origHash.slice(0, 12)}…)`);
}

const transX = (entity) =>
  (entity?.components ?? []).find((c) => c.type_id === TYPE_ID)?.values?.translation?.x;

/** One timed SDK operation; bytes = JSON length of the value the
 * client received (declared proxy, same measure on both SDK routes). */
async function timedOp(route, ops, name, fn) {
  const t0 = performance.now();
  try {
    const r = await fn();
    const ms = Math.round(performance.now() - t0);
    const bytes = JSON.stringify(r ?? null).length;
    ops.push({ op: name, ms, bytes, ok: true });
    log(`${route}.op`, { op: name, ms, bytes, ok: true });
    return r;
  } catch (e) {
    const ms = Math.round(performance.now() - t0);
    const info = e?.info ?? { kind: "unknown", message: String(e?.message ?? e) };
    ops.push({ op: name, ms, bytes: JSON.stringify(info).length, ok: false, kind: info.kind });
    log(`${route}.op`, { op: name, ms, ok: false, error: info });
    return { __error: info };
  }
}

/** The identical op sequence every route must perform. */
async function runSdkRoute(route, transport, mcpTransport) {
  const projectDir = copies[route];
  const sdk = new EditorSdk({ projectDir, transport });
  const ops = [];
  const wall0 = performance.now();
  // Discovery (AC1): capability inventory, recorded — never asserted
  // against any fixed global count.
  const disc = await timedOp(route, ops, "capabilities(discovery)", () =>
    sdk.capabilities());
  const discCount = disc?.capabilities?.length ?? disc?.entries?.length ?? null;
  log(`${route}.discovery`, { op: "capabilities", entries: discCount });
  const meta = await timedOp(route, ops, "getScene", () => sdk.getScene(SCENE_PATH));
  const rev0 = meta.revision;
  check(typeof rev0 === "string" && rev0.length > 0, `${route} getScene revision`);
  // Negative-value probe: semilla_1 x=-120 (H5: argv routes reject
  // negative scalars). If accepted, revert to -160 immediately;
  // the reverted revision must equal rev0 (content-hash revision).
  const neg = await timedOp(route, ops, "setComponentField(semilla_1 x=-120 probe)", () =>
    sdk.setComponentField({
      path: SCENE_PATH, entityId: "semilla_1", typeId: TYPE_ID,
      fieldPath: FIELD_PATH, value: -120, expectedRevision: rev0,
    }));
  let negSummary;
  if (neg.__error) {
    negSummary = { ok: false, kind: neg.__error.kind };
  } else {
    const back = await timedOp(route, ops, "setComponentField(semilla_1 revert -160)", () =>
      sdk.setComponentField({
        path: SCENE_PATH, entityId: "semilla_1", typeId: TYPE_ID,
        fieldPath: FIELD_PATH, value: -160, expectedRevision: neg.revision,
      }));
    negSummary = { ok: back.ok === true, revertedRevision: back.revision ?? null };
    check(back.revision === rev0, `${route} negative probe reverted to rev0`);
  }
  log(`${route}.negative_probe`, negSummary);
  const before = await timedOp(route, ops, "getEntity(before)", () =>
    sdk.getEntity(SCENE_PATH, ENTITY_ID));
  check(transX(before.entity) === FROM_X, `${route} before x=${FROM_X}`);
  const edited = await timedOp(route, ops, "setComponentField", () =>
    sdk.setComponentField({
      path: SCENE_PATH, entityId: ENTITY_ID, typeId: TYPE_ID,
      fieldPath: FIELD_PATH, value: TO_X, expectedRevision: rev0,
    }));
  check(edited.ok === true, `${route} setComponentField ok`);
  check(edited.revision !== rev0, `${route} revision changed`);
  const stale = await timedOp(route, ops, "setComponentField(stale-rev probe)", () =>
    sdk.setComponentField({
      path: SCENE_PATH, entityId: ENTITY_ID, typeId: TYPE_ID,
      fieldPath: FIELD_PATH, value: 999, expectedRevision: rev0,
    }));
  check(stale.__error?.kind === "revision_conflict",
    `${route} stale revision refused (revision_conflict)`);
  const after = await timedOp(route, ops, "getEntity(after)", () =>
    sdk.getEntity(SCENE_PATH, ENTITY_ID));
  check(transX(after.entity) === TO_X, `${route} after x=${TO_X} (stale probe did not overwrite)`);
  const wallMs = Math.round(performance.now() - wall0);
  const summary = {
    route, ops, opCount: ops.length, negativeProbe: negSummary,
    opBytes: ops.reduce((a, o) => a + o.bytes, 0),
    wallMs, revision0: rev0, revision: edited.revision,
    ...(mcpTransport ? { mcpStats: mcpTransport.mcpStats() } : {}),
  };
  log(`${route}.summary`, summary);
  return { summary, sdk };
}

// ── Route 1: SDK over persistent transport ─────────────────────────
const persistent = createNodePersistentTransport({ serverPath: sdkServer });
const sdkRoute = await runSdkRoute("sdk", persistent, null);
await persistent.dispose();
check(true, "sdk persistent transport disposed");

// ── Route 2: SDK over MCP transport (stdio editor-mcp-server) ─────
const mcpTransport = createNodeMcpTransport({
  serverPath: mcpServer, projectDir: copies.mcp,
});
const mcpRoute = await runSdkRoute("mcp", mcpTransport, mcpTransport);
const statsAfterRoute = mcpTransport.mcpStats();
await mcpTransport.dispose();
check(true, "mcp transport disposed");
log("mcp.stats", statsAfterRoute);

// ── Raw MCP discovery probe (AC1): initialize + tools/list ────────
async function rawToolsList(projectDir) {
  return new Promise((resolvePromise, reject) => {
    const proc = spawn(mcpServer, ["--project-dir", projectDir], {
      stdio: ["pipe", "pipe", "pipe"],
    });
    let outBytes = 0, inBytes = 0, buf = "";
    const timer = setTimeout(() => { proc.kill("SIGKILL"); reject(new Error("tools/list timeout")); }, 15000);
    const send = (obj) => { const s = JSON.stringify(obj) + "\n"; inBytes += Buffer.byteLength(s); proc.stdin.write(s); };
    proc.stdout.on("data", (chunk) => {
      outBytes += chunk.length; buf += String(chunk);
      let nl;
      while ((nl = buf.indexOf("\n")) >= 0) {
        const line = buf.slice(0, nl); buf = buf.slice(nl + 1);
        if (!line.trim()) continue;
        let msg; try { msg = JSON.parse(line); } catch { continue; }
        if (msg.id === 2) {
          clearTimeout(timer);
          const tools = msg.result?.tools ?? [];
          proc.stdin.end();
          resolvePromise({
            toolsTotal: tools.length,
            relevant: tools.filter((t) => ["component.set_field", "entity.get", "scene.get", "discover", "describe"].includes(t.name))
              .map((t) => t.name),
            inBytes, outBytes,
          });
        }
      }
    });
    proc.on("error", (e) => { clearTimeout(timer); reject(e); });
    send({ jsonrpc: "2.0", id: 1, method: "initialize", params: {
      protocolVersion: "2024-11-05", capabilities: {},
      clientInfo: { name: "task560-probe", version: "0" } } });
    send({ jsonrpc: "2.0", method: "notifications/initialized" });
    send({ jsonrpc: "2.0", id: 2, method: "tools/list", params: {} });
  });
}
const rawDiscovery = await rawToolsList(copies.mcp);
log("mcp.raw.tools-list", rawDiscovery);

// ── Route 3: Code Mode (OpenSandbox; fail-closed without provider) ─
function runCodeMode(withProvider) {
  const env = { ...process.env };
  delete env.EDITOR_CODEMODE_OPENSANDBOX_URL;
  delete env.EDITOR_CODEMODE_OPENSANDBOX_API_KEY;
  if (withProvider) {
    env.EDITOR_CODEMODE_OPENSANDBOX_URL = process.env.EDITOR_CODEMODE_OPENSANDBOX_URL;
    env.EDITOR_CODEMODE_OPENSANDBOX_API_KEY = process.env.EDITOR_CODEMODE_OPENSANDBOX_API_KEY ?? "";
  }
  const t0 = performance.now();
  const r = spawnSync(codeModeBin, [
    "--project-dir", copies.codemode,
    "--program", join(here, "codemode-move-semilla-560.js"),
    "--allow-tool", "discover", "--allow-tool", "scene.get",
    "--allow-tool", "entity.get", "--allow-tool", "component.set_field",
    "--timeout-ms", "60000", "--max-calls", "32",
  ], { encoding: "utf8", env, timeout: 120000 });
  const wallMs = Math.round(performance.now() - t0);
  let envelope = null;
  for (const line of (r.stdout ?? "").split("\n")) {
    try { envelope = JSON.parse(line); } catch { /* keep scanning */ }
  }
  log("codemode.run", {
    withProvider, wallMs, exit: r.status, envelope,
    stdoutTail: (r.stdout ?? "").split("\n").filter(Boolean).slice(-12),
    stderrTail: (r.stderr ?? "").split("\n").filter(Boolean).slice(-5),
  });
  return { wallMs, exit: r.status, envelope, stdout: r.stdout ?? "" };
}
let codeModeSummary;
const providerUrl = process.env.EDITOR_CODEMODE_OPENSANDBOX_URL;
if (!providerUrl) {
  const probe = runCodeMode(false);
  codeModeSummary = {
    route: "codemode", status: "NOT_RUN",
    cause: probe.envelope?.outcome ?? `exit ${probe.exit} without provider`,
    command: "EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:<port> EDITOR_CODEMODE_OPENSANDBOX_API_KEY=<key> editor-code-mode --project-dir <copy> --program examples/lumi/codemode-move-semilla-560.js --allow-tool discover --allow-tool scene.get --allow-tool entity.get --allow-tool component.set_field",
    probeExit: probe.exit, probeWallMs: probe.wallMs,
  };
  log("codemode.summary", codeModeSummary);
} else {
  const run = runCodeMode(true);
  const env = run.envelope ?? {};
  const programPassed = run.stdout.includes("TASK560CM PASS");
  codeModeSummary = {
    route: "codemode", status: programPassed ? "PASS" : "FAIL",
    wallMs: run.wallMs, exit: run.exit,
    outcome: env.outcome ?? null, mcp_calls: env.mcp_calls ?? null,
    payload_bytes: env.payload_bytes ?? null, tools_used: env.tools_used ?? null,
  };
  log("codemode.summary", codeModeSummary);
  check(programPassed, "codemode program printed TASK560CM PASS");
}

// ── Shared external verification: play each edited copy ────────────
function playWin(route) {
  const sceneFile = join(copies[route], SCENE_PATH);
  const r = spawnSync(playScene, ["--scene", sceneFile, "--inputs", WIN_TOKENS], { encoding: "utf8" });
  const line = (r.stdout + r.stderr).split("\n").find((l) => l.startsWith("RESULT")) ?? "";
  log("play", { route, exit: r.status, line });
  return { exit: r.status, line };
}
const plays = {};
for (const route of Object.keys(copies)) {
  if (route === "codemode" && codeModeSummary.status !== "PASS") continue;
  plays[route] = playWin(route);
  check(plays[route].line.includes("outcome=win"),
    `${route} edited copy still winnable (play-scene win)`);
}

// ── Equivalence: edited copies byte-identical across routes ────────
const editedHashes = {};
for (const [route, dir] of Object.entries(copies)) {
  editedHashes[route] = sha256(readFileSync(join(dir, SCENE_PATH)));
}
log("edited-hashes", editedHashes);
check(editedHashes.sdk === editedHashes.mcp, "sdk and mcp edits byte-identical");
if (codeModeSummary.status === "PASS") {
  check(editedHashes.codemode === editedHashes.sdk, "codemode edit byte-identical to sdk");
}

const summary = {
  edit: `${ENTITY_ID} ${TYPE_ID}.${FIELD_PATH} ${FROM_X}->${TO_X}`,
  tokens: "NOT_RUN (no LLM / no real token counter in this loop)",
  sdk: sdkRoute.summary, mcp: mcpRoute.summary,
  mcpRawDiscovery: rawDiscovery, codemode: codeModeSummary,
  plays, editedHashes, workRoot, keepCopies,
};
log("SUMMARY", summary);
console.log("TASK560 COMPARE PASS");
if (!keepCopies) rmSync(workRoot, { recursive: true, force: true });
else log("kept", { workRoot });
if (codeModeSummary.status === "FAIL") process.exit(1);
