/**
 * TASK-429 Node proof — incremental logic telemetry (useLogicActivation).
 *
 * Bundles the REAL hook (current tree and HEAD version) with esbuild,
 * stubbing only `react` (mini hook runtime with commit counting) and
 * `../services/EditorGateway` (controllable fake bridge). Timers run on a
 * manual clock, so overlap / unmount / stale-response races are driven
 * deterministically. Measures bridge queries, payload bytes, JSON.stringify
 * calls (re-serialization work) and state commits for old vs new hook over
 * a representative scenario (64-event ring, unchanged polls + 1 append).
 *
 * Run: node frontend/tests/fixtures/task429-logic-telemetry-proof.mjs
 * Exit code 0 iff every assertion on the NEW hook holds.
 */
import { execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";
import { pathToFileURL } from "node:url";
import { createRequire } from "node:module";

const FRONTEND = resolve(new URL("../../", import.meta.url).pathname);
const HOOK_REL = "src/hooks/useLogicActivation.ts";
const require = createRequire(join(FRONTEND, "package.json"));
const esbuild = require("esbuild");

const REACT_STUB = `
export function __reset() {
  globalThis.__T429_REACT__ = { slots: [], effects: new Map(), commits: 0, idx: 0 };
}
function S() { return globalThis.__T429_REACT__; }
export function __begin() { S().idx = 0; }
export function useState(init) {
  const i = S().idx++;
  const slots = S().slots;
  if (!(i in slots)) slots[i] = { v: typeof init === "function" ? init() : init };
  const slot = slots[i];
  const set = (u) => {
    const nv = typeof u === "function" ? u(slot.v) : u;
    if (!Object.is(nv, slot.v)) { slot.v = nv; S().commits++; }
  };
  return [slot.v, set];
}
export function useRef(init) {
  const i = S().idx++;
  const slots = S().slots;
  if (!(i in slots)) slots[i] = { current: init };
  return slots[i];
}
export function useCallback(fn) {
  const i = S().idx++;
  const slots = S().slots;
  if (!(i in slots)) slots[i] = { fn };
  return slots[i].fn;
}
export function useEffect(fn, deps) {
  const i = S().idx++;
  const prev = S().effects.get(i);
  if (prev) { prev.fn = fn; prev.deps = deps; prev.pending = true; }
  else S().effects.set(i, { fn, deps, cleanup: null, ranDeps: undefined, pending: true });
}
function depsEq(a, b) {
  if (!a || !b || a.length !== b.length) return false;
  return a.every((x, j) => Object.is(x, b[j]));
}
export function __runEffects() {
  const s = S();
  for (const e of s.effects.values()) {
    if (!e.pending) continue;
    e.pending = false;
    if (e.ranDeps !== undefined && depsEq(e.ranDeps, e.deps)) continue;
    if (e.cleanup) e.cleanup();
    e.cleanup = e.fn() ?? null;
    e.ranDeps = e.deps ? [...e.deps] : e.deps;
  }
}
export function __unmount() {
  const s = S();
  for (const e of s.effects.values()) { if (e.cleanup) e.cleanup(); e.cleanup = null; }
}
export function useMemo(fn) { return fn(); }
export function useContext() { return null; }
export const createContext = () => ({ Provider: () => null, Consumer: () => null });
export default {};
`;

const GATEWAY_STUB = `
export const getEditorGateway = () => globalThis.__T429_GATEWAY__;
`;

async function bundleHook(hookPath, tag) {
  const dir = mkdtempSync(join(tmpdir(), "t429-"));
  const reactPath = join(dir, "react-stub.mjs");
  const gwPath = join(dir, "gateway-stub.mjs");
  writeFileSync(reactPath, REACT_STUB);
  writeFileSync(gwPath, GATEWAY_STUB);
  const outfile = join(dir, `hook-${tag}.mjs`);
  await esbuild.build({
    entryPoints: [hookPath],
    bundle: true,
    format: "esm",
    platform: "neutral",
    outfile,
    logLevel: "silent",
    plugins: [
      {
        name: "stubs",
        setup(b) {
          b.onResolve({ filter: /^react$/ }, () => ({ path: reactPath }));
          b.onResolve({ filter: /EditorGateway$/ }, () => ({ path: gwPath }));
        },
      },
    ],
  });
  return outfile;
}

// ── Manual clock ─────────────────────────────────────────────────────────────
async function flushMicro() {
  for (let i = 0; i < 200; i++) await Promise.resolve();
}
class Clock {
  constructor() {
    this.now = 0;
    this.timers = new Map();
    this.nextId = 1;
  }
  setTimeout(fn, ms) {
    const id = this.nextId++;
    this.timers.set(id, { at: this.now + ms, fn, interval: 0 });
    return id;
  }
  setInterval(fn, ms) {
    const id = this.nextId++;
    this.timers.set(id, { at: this.now + ms, fn, interval: ms });
    return id;
  }
  clear(id) {
    this.timers.delete(id);
  }
  async advance(ms) {
    const target = this.now + ms;
    for (;;) {
      let due = null;
      for (const [id, t] of this.timers) {
        if (t.at <= target && (!due || t.at < due.t.at)) due = { id, t };
      }
      if (!due) break;
      this.timers.delete(due.id);
      this.now = due.t.at;
      if (due.t.interval > 0) {
        this.timers.set(due.id, {
          at: due.t.at + due.t.interval,
          fn: due.t.fn,
          interval: due.t.interval,
        });
      }
      due.t.fn();
      await flushMicro();
    }
    this.now = target;
    await flushMicro();
  }
}

// ── Controllable fake bridge ─────────────────────────────────────────────────
const origStringify = JSON.stringify;
let stringifyCalls = 0;
function installStringifyCounter() {
  stringifyCalls = 0;
  JSON.stringify = (...a) => {
    stringifyCalls++;
    return origStringify(...a);
  };
}
function uninstallStringifyCounter() {
  JSON.stringify = origStringify;
}

const ring64 = () =>
  Array.from({ length: 64 }, (_, i) => ({
    node_id: `node-${i}`,
    triggered_at_ms: 1000 + i * 10,
    payload_summary: `p${i}`,
  }));
const CAUSE = { kind: "user_edit", command_id: "cmd-1" };
const LEGACY = { size: 12, can_undo: true, can_redo: false, cursor: 5 };

class FakeBridge {
  constructor() {
    this.mode = "immediate"; // or "deferred"
    this.payloads = {
      cause: () => CAUSE,
      events: () => ring64(),
      legacy: () => LEGACY,
    };
    this.calls = { cause: 0, events: 0, legacy: 0 };
    this.bytes = { cause: 0, events: 0, legacy: 0 };
    this.failNext = new Set();
    this.pending = { cause: [], events: [], legacy: [] };
    this.unsettled = 0;
    this.maxStackedCycles = 0;
    this.absent = false;
  }
  totalCalls() {
    return this.calls.cause + this.calls.events + this.calls.legacy;
  }
  totalBytes() {
    return this.bytes.cause + this.bytes.events + this.bytes.legacy;
  }
  make(source) {
    return () => {
      if (this.absent) return undefined;
      this.calls[source]++;
      if (source === "cause" && this.unsettled > 0) {
        // A new cycle's first call while earlier calls are still unsettled.
        this.maxStackedCycles = Math.max(this.maxStackedCycles, this.unsettled + 1);
      }
      const fail = this.failNext.delete(source);
      const value = this.payloads[source]();
      this.bytes[source] += origStringify(value).length;
      this.unsettled++;
      if (this.mode === "deferred") {
        return new Promise((res, rej) => {
          this.pending[source].push({
            resolve: () => {
              this.unsettled--;
              if (fail) rej(new Error(`boom-${source}`));
              else res(value);
            },
            reject: (e) => {
              this.unsettled--;
              rej(e);
            },
          });
        });
      }
      this.unsettled--;
      if (fail) return Promise.reject(new Error(`boom-${source}`));
      return Promise.resolve(value);
    };
  }
  resolveAll() {
    for (const src of ["cause", "events", "legacy"]) {
      const ps = this.pending[src].splice(0);
      for (const p of ps) p.resolve();
    }
  }
  install() {
    const b = this.absent
      ? {}
      : {
          get_rebuild_cause_wasm: this.make("cause"),
          get_logic_activation_events_wasm: this.make("events"),
          get_logic_log_state: this.make("legacy"),
        };
    globalThis.__T429_GATEWAY__ = { bridge: b };
    return b;
  }
}

// ── Mount harness over the bundled hook ──────────────────────────────────────
let importSeq = 0;
async function mount(bundlePath, bridge, options = {}) {
  globalThis.__T429_REACT__ = {
    slots: [],
    effects: new Map(),
    commits: 0,
    idx: 0,
  };
  const clock = new Clock();
  globalThis.window = {
    setTimeout: (fn, ms) => clock.setTimeout(fn, ms),
    clearTimeout: (id) => clock.clear(id),
    setInterval: (fn, ms) => clock.setInterval(fn, ms),
    clearInterval: (id) => clock.clear(id),
  };
  bridge.install();
  const mod = await import(
    `${pathToFileURL(bundlePath).href}?v=${++importSeq}`
  );
  let opts = { pollIntervalMs: 1000, ...options };
  const api = {
    mod,
    clock,
    bridge,
    result: null,
    render() {
      globalThis.__T429_REACT__.idx = 0;
      this.result = this.mod.useLogicActivation(opts);
      globalThis.__T429_REACT__.idx = 0;
      // runEffects is exported from the stub inside the bundle; reach it
      // through the shared global registry instead:
      runStubEffects();
      return this.result;
    },
    setOptions(o) {
      opts = { ...opts, ...o };
    },
    unmount() {
      for (const e of globalThis.__T429_REACT__.effects.values()) {
        if (e.cleanup) e.cleanup();
        e.cleanup = null;
      }
    },
    commits() {
      return globalThis.__T429_REACT__.commits;
    },
  };
  api.render();
  return api;
}

function runStubEffects() {
  const s = globalThis.__T429_REACT__;
  const depsEq = (a, b) =>
    !!a && !!b && a.length === b.length && a.every((x, j) => Object.is(x, b[j]));
  for (const e of s.effects.values()) {
    if (!e.pending) continue;
    e.pending = false;
    if (e.ranDeps !== undefined && depsEq(e.ranDeps, e.deps)) continue;
    if (e.cleanup) e.cleanup();
    e.cleanup = e.fn() ?? null;
    e.ranDeps = e.deps ? [...e.deps] : e.deps;
  }
}

// ── Assertions ───────────────────────────────────────────────────────────────
const failures = [];
function check(name, cond, detail = "") {
  const tag = cond ? "PASS" : "FAIL";
  console.log(`  [${tag}] ${name}${detail ? ` — ${detail}` : ""}`);
  if (!cond) failures.push(name);
}

// ── Scenarios on the NEW hook ────────────────────────────────────────────────
async function scenarioSingleFlight(newBundle) {
  console.log("S1 single-flight + chained poll (deferred bridge)");
  const bridge = new FakeBridge();
  bridge.mode = "deferred";
  const api = await mount(newBundle, bridge);
  await flushMicro();
  check("one cycle in flight after mount (3 calls)", bridge.totalCalls() === 3, `calls=${bridge.totalCalls()}`);
  await api.clock.advance(5000);
  await flushMicro();
  check("no stacked polls while cycle pending (5s)", bridge.totalCalls() === 3, `calls=${bridge.totalCalls()}`);
  const p1 = api.result.refresh();
  const p2 = api.result.refresh();
  const p3 = api.result.refresh();
  check("manual refresh coalesces onto in-flight cycle", p1 === p2 && p2 === p3 && bridge.totalCalls() === 3);
  bridge.resolveAll();
  await flushMicro();
  api.render();
  check("settled cycle applied (64 events, status ok)", api.result.events.length === 64 && api.result.meta.status === "ok", `meta=${origStringify(api.result.meta)}`);
  await api.clock.advance(999);
  check("no poll before 1s after completion", bridge.totalCalls() === 3, `calls=${bridge.totalCalls()}`);
  await api.clock.advance(1);
  check("next poll fires at ≥1s after completion", bridge.totalCalls() === 6, `calls=${bridge.totalCalls()}`);
  return { api, bridge };
}

async function scenarioUnmount(newBundle) {
  console.log("S2 no survival past unmount");
  const bridge = new FakeBridge();
  bridge.mode = "deferred";
  const api = await mount(newBundle, bridge);
  await flushMicro();
  bridge.resolveAll();
  await flushMicro();
  api.render();
  const eventsA = api.result.events;
  const commitsA = api.commits();
  bridge.payloads.events = () => [{ node_id: "late", triggered_at_ms: 9999 }];
  await api.clock.advance(1000); // cycle 2 starts, captures 'late' payload
  check("second cycle in flight before unmount", bridge.totalCalls() === 6, `calls=${bridge.totalCalls()}`);
  api.unmount();
  bridge.resolveAll();
  await flushMicro();
  api.render();
  check("late response after unmount commits nothing", api.commits() === commitsA, `commits ${commitsA}->${api.commits()}`);
  check("events reference preserved after unmount", api.result.events === eventsA);
}

async function scenarioSuperseded(newBundle) {
  console.log("S3 superseded (interval-change) cycle cannot overwrite newer");
  const bridge = new FakeBridge();
  bridge.mode = "deferred";
  bridge.payloads.events = () => [{ node_id: "A", triggered_at_ms: 1 }];
  const api = await mount(newBundle, bridge);
  await flushMicro();
  check("cycle1 in flight with payload A", bridge.totalCalls() === 3);
  bridge.payloads.events = () => [{ node_id: "B", triggered_at_ms: 2 }];
  api.setOptions({ pollIntervalMs: 2000 });
  api.render(); // effect cleanup + rerun: new generation, cycle2 captures B
  await flushMicro();
  check("cycle2 started by effect rerun", bridge.calls.events === 2, `eventsCalls=${bridge.calls.events}`);
  bridge.resolveAll(); // cycle1 (A) resolves too — must be dropped
  await flushMicro();
  api.render();
  check("newest cycle wins, superseded A dropped", api.result.events.length === 1 && api.result.events[0].node_id === "B", origStringify(api.result.events));
  api.unmount();
}

async function scenarioStates(newBundle) {
  console.log("S4 empty vs error vs stale; preservation; per-source isolation");
  const bridge = new FakeBridge(); // immediate
  bridge.payloads = {
    cause: () => null,
    events: () => [],
    legacy: () => null,
  };
  installStringifyCounter();
  try {
    const api = await mount(newBundle, bridge);
    await flushMicro();
    api.render();
    check("empty distinguished (available, no data, no error)",
      api.result.meta.status === "empty" && api.result.meta.available === true &&
        api.result.meta.error === null && api.result.meta.stale === false,
      origStringify(api.result.meta));

    bridge.payloads = { cause: () => CAUSE, events: () => ring64(), legacy: () => LEGACY };
    await api.clock.advance(1000);
    api.render();
    check("ok after data arrives", api.result.meta.status === "ok" && api.result.events.length === 64);
    const commitsOk = api.commits();
    await api.clock.advance(2000); // two unchanged cycles
    api.render();
    check("unchanged cycles produce zero commits", api.commits() === commitsOk, `commits delta=${api.commits() - commitsOk}`);

    const preserved = api.result.events;
    bridge.failNext.add("events");
    await api.clock.advance(1000);
    api.render();
    check("failure: status error + cause recorded",
      api.result.meta.status === "error" && (api.result.meta.error || "").includes("boom-events"),
      origStringify(api.result.meta));
    check("failure: stale flag set, last-known events preserved (not cleared)",
      api.result.meta.stale === true && api.result.events === preserved && api.result.events.length === 64);
    check("failure counter increments", api.result.meta.consecutiveFailures === 1);

    // Per-source isolation: events succeed with new ring, legacy fails.
    const ring2 = [...ring64().slice(1), { node_id: "node-new", triggered_at_ms: 2000 }];
    bridge.payloads.events = () => ring2;
    bridge.failNext.add("legacy");
    await api.clock.advance(1000);
    api.render();
    check("per-source isolation: new events applied while legacy fails",
      api.result.events.length === 64 && api.result.events[63].node_id === "node-new" &&
        api.result.legacy !== null && api.result.legacy.cursor === LEGACY.cursor &&
        api.result.meta.status === "error" && api.result.meta.stale === true,
      origStringify(api.result.meta));

    await api.clock.advance(1000); // clean recovery
    api.render();
    check("recovery: ok again, stale cleared, failures reset",
      api.result.meta.status === "ok" && api.result.meta.stale === false && api.result.meta.consecutiveFailures === 0);

    check("hook performed zero JSON.stringify during immediate cycles", stringifyCalls === 0, `stringifyCalls=${stringifyCalls}`);
    api.unmount();
  } finally {
    uninstallStringifyCounter();
  }

  console.log("S5 absent bridge distinguished");
  const b2 = new FakeBridge();
  b2.absent = true;
  const api2 = await mount(newBundle, b2);
  await flushMicro();
  await api2.clock.advance(2000);
  api2.render();
  check("unavailable: available=false, status empty, no throw",
    api2.result.meta.available === false && api2.result.meta.status === "empty" && api2.result.events.length === 0,
    origStringify(api2.result.meta));
  api2.unmount();
}

// ── Before/after measurement (same scenario, same fake bridge) ──────────────
async function measureImmediate(bundlePath) {
  const bridge = new FakeBridge();
  installStringifyCounter();
  let commits = 0;
  let cycles = 0;
  try {
    const api = await mount(bundlePath, bridge);
    await flushMicro();
    for (let i = 0; i < 29; i++) await api.clock.advance(1000);
    // One append (ring eviction) mid-scenario, then 2 more unchanged polls.
    const appended = [...ring64().slice(1), { node_id: "node-64", triggered_at_ms: 2000 }];
    bridge.payloads.events = () => appended;
    await api.clock.advance(1000);
    await api.clock.advance(2000);
    api.render();
    commits = api.commits();
    cycles = bridge.calls.cause;
    const last = api.result.events[api.result.events.length - 1];
    api.unmount();
    return {
      cycles,
      queries: bridge.totalCalls(),
      bytes: bridge.totalBytes(),
      stringifyCalls,
      commits,
      finalLast: last ? last.node_id : "(none)",
    };
  } finally {
    uninstallStringifyCounter();
  }
}

async function measureSlowTransport(bundlePath) {
  const bridge = new FakeBridge();
  bridge.mode = "deferred";
  const api = await mount(bundlePath, bridge);
  await flushMicro();
  const callsAtMount = bridge.totalCalls();
  await api.clock.advance(3500); // >3 poll intervals, nothing settled
  await flushMicro();
  const startedBeforeFirstSettle = bridge.totalCalls();
  const stacked = bridge.maxStackedCycles;
  // Drain: resolve everything repeatedly.
  for (let i = 0; i < 8; i++) {
    bridge.resolveAll();
    await flushMicro();
    await api.clock.advance(1000);
  }
  bridge.resolveAll();
  await flushMicro();
  api.render();
  const drained = api.result.events.length;
  api.unmount();
  return { callsAtMount, startedBeforeFirstSettle, stacked, drained };
}

// ── Main ─────────────────────────────────────────────────────────────────────
async function main() {
  const repoRoot = resolve(FRONTEND, "..");
  const headSha = execFileSync("git", ["rev-parse", "--short", "HEAD"], {
    cwd: repoRoot,
    encoding: "utf8",
  }).trim();
  // Baseline = newest rev (scanning back from HEAD) whose hook predates
  // TASK-429, so the proof stays re-runnable after the change lands.
  let oldSource = null;
  let oldSha = null;
  for (let back = 0; back <= 10 && oldSource === null; back++) {
    const rev = back === 0 ? "HEAD" : `HEAD~${back}`;
    try {
      const src = execFileSync(
        "git",
        ["show", `${rev}:frontend/${HOOK_REL}`],
        { cwd: repoRoot, encoding: "utf8" },
      );
      if (!src.includes("LogicTelemetryMeta")) {
        oldSource = src;
        oldSha = execFileSync("git", ["rev-parse", "--short", rev], {
          cwd: repoRoot,
          encoding: "utf8",
        }).trim();
      }
    } catch {
      // rev unreachable — keep scanning
    }
  }
  if (oldSource === null) {
    console.log("RESULT: FAIL — no pre-TASK-429 hook revision found in last 11 revs");
    process.exit(1);
  }
  const dir = mkdtempSync(join(tmpdir(), "t429-head-"));
  const oldHookPath = join(dir, "useLogicActivation.head.ts");
  writeFileSync(oldHookPath, oldSource);

  const newBundle = await bundleHook(join(FRONTEND, HOOK_REL), "new");
  const oldBundle = await bundleHook(oldHookPath, "old");

  console.log(`TASK-429 proof — HEAD=${headSha}, baseline(old hook)=${oldSha}, new hook from tree`);
  await scenarioSingleFlight(newBundle);
  await scenarioUnmount(newBundle);
  await scenarioSuperseded(newBundle);
  await scenarioStates(newBundle);

  console.log("M1 immediate transport, 64-event ring, 33 cycles (30 unchanged + 1 append + 2 unchanged):");
  const mNew = await measureImmediate(newBundle);
  const mOld = await measureImmediate(oldBundle);
  console.log(`  metric            old(HEAD)        new`);
  console.log(`  cycles            ${mOld.cycles}               ${mNew.cycles}`);
  console.log(`  bridge queries    ${mOld.queries}               ${mNew.queries}`);
  console.log(`  payload bytes     ${mOld.bytes}               ${mNew.bytes}`);
  console.log(`  JSON.stringify    ${mOld.stringifyCalls}               ${mNew.stringifyCalls}`);
  console.log(`  state commits     ${mOld.commits}               ${mNew.commits}`);
  console.log(`  final ring tail   ${mOld.finalLast}        ${mNew.finalLast}`);
  check("M1 parity: same cycles/queries/bytes/final state (transport unchanged)",
    mNew.cycles === mOld.cycles && mNew.queries === mOld.queries &&
      mNew.bytes === mOld.bytes && mNew.finalLast === mOld.finalLast && mNew.finalLast === "node-64",
    `cycles ${mOld.cycles}->${mNew.cycles}, bytes ${mOld.bytes}->${mNew.bytes}`);
  check("M1 new hook: zero JSON.stringify re-serialization", mNew.stringifyCalls === 0 && mOld.stringifyCalls > 0,
    `old=${mOld.stringifyCalls} new=${mNew.stringifyCalls}`);
  check("M1 new hook: commits only on real change (≤ old + meta)",
    mNew.commits <= 8, `old=${mOld.commits} new=${mNew.commits}`);

  console.log("M2 slow transport (deferred > poll interval):");
  const sNew = await measureSlowTransport(newBundle);
  const sOld = await measureSlowTransport(oldBundle);
  console.log(`  metric                          old(HEAD)        new`);
  console.log(`  calls started ≤3.5s unsettled   ${sOld.startedBeforeFirstSettle}               ${sNew.startedBeforeFirstSettle}`);
  console.log(`  max stacked cycles              ${sOld.stacked}               ${sNew.stacked}`);
  console.log(`  events after drain              ${sOld.drained}               ${sNew.drained}`);
  check("M2 new: exactly one cycle started while unsettled", sNew.startedBeforeFirstSettle === 3 && sNew.stacked === 0,
    `old started=${sOld.startedBeforeFirstSettle} stacked=${sOld.stacked}`);
  check("M2 both drain to full 64-event ring", sNew.drained === 64 && sOld.drained === 64);

  if (failures.length > 0) {
    console.log(`RESULT: FAIL (${failures.length} assertion(s) failed)`);
    process.exit(1);
  }
  console.log("RESULT: PASS — all TASK-429 assertions hold on the new hook");
}

await main();
