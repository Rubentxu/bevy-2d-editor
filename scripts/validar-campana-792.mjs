#!/usr/bin/env node
/**
 * validar-campana-792.mjs — TASK-792 campaign verification over
 * the distributed Linux package after editing a level resource.
 *
 * AC1  Edit nivel-1 `pickup_1` editor.Transform2D.translation.x
 *      (-180 -> -172, still winnable with the committed script):
 *      agent route edits a clean project copy through
 *      `editor-scene-cli component-set-field` (revision-guarded,
 *      the same SceneService the MCP server consumes); the GUI
 *      route is the Playwright spec
 *      frontend/tests/task792-gravedad-edit.spec.ts (Inspector
 *      edit + Ctrl+S + backup export; its evidence/copy default
 *      to <repo>/target/task792-gui, override with --gui-dir).
 *      Equivalence is judged on the package-consumed identity:
 *      load snapshots by stable entity id (translation +
 *      PlatformCollider) of the GUI-exported scene vs the
 *      agent-edited scene, with a full semantic diff recorded.
 *      The package is then built (TASK-580 build + TASK-582
 *      export) from the agent-edited copy, extracted to a NEW
 *      path (with spaces, no editor around), and the packaged
 *      nivel-1 scene SHA must equal the edited revision.
 * AC2  Per level over the packaged player: transition chain,
 *      jump apex, platform landings, enemy presence + defeat
 *      contact, collectible contacts, victory (declared RESULT
 *      corroborated by consumed trace), restart restoration.
 *      Camera/HUD/pause are NOT_RUN in headless packaged traces
 *      (window interaction belongs to TASK-638, kept separate);
 *      animation/sound are ABSENT where the authored scenes
 *      carry no such components/assets; nivel-7 platforms are
 *      ABSENT by design. Every absence is recorded per level.
 * AC3  Restore after process restart: the campaign save written
 *      by the chain run is loaded through the Rust domain
 *      (`package-verification save-checkpoint`, checksum-checked
 *      by SaveStore), then a NEW player process resumes the same
 *      save dir --from nivel-5; save checkpoint identity and the
 *      nivel-5 level checkpoint must compare identical through
 *      the Rust comparator. A checkpoint without evidence is
 *      NOT_RUN, never a pass.
 * AC4  Deliberate failure: the extracted nivel-3 pickup_1 is
 *      moved off its platform (x=-500) and re-run in the
 *      packaged player; that executed failure is fed to the
 *      Rust evaluator as nivel-3 evidence and must turn the
 *      global verdict to fail even though the unmutated chain
 *      recorded a nivel-3 victory earlier in this same run.
 *
 * The verdict domain lives in Rust
 * (crates/gameplay-runtime/src/package_verification.rs); this
 * script is the adapter that executes the real package and
 * collects facts. Exit 0 only when the Rust report is pass and
 * AC1/AC3/AC4 checks pass; partial (missing surfaces) and fail
 * both exit 1 (TASK-599 precedent: never a silent pass).
 *
 * Usage:
 *   node scripts/validar-campana-792.mjs [--project <src-project>]
 *        [--gui-dir <dir>] [--work <dir>] [--keep]
 *        [--out <evidence.json>] [--skip-package]
 *
 * Binaries (all required; build with bld):
 *   bld rust cargo build -p editor-bevy --bin play-scene --bin play-window --bin editor-scene-cli
 *   bld rust cargo build -p editor-application --bin editor-build-cli
 *   bld rust cargo build -p gameplay-runtime --bin package-verification
 * Env overrides: PLAY_SCENE_BIN, PLAY_WINDOW_BIN, EDITOR_SCENE_CLI,
 * BEVY2D_BUILD_CLI, PACKAGE_VERIFICATION_BIN.
 * Default evidence: examples/lumi/campana/gravedad/resultados-792.json
 */
import { spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import {
  cpSync,
  existsSync,
  mkdirSync,
  mkdtempSync,
  readdirSync,
  readFileSync,
  rmSync,
  statSync,
  writeFileSync,
} from "node:fs";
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
const has = (name) => args.includes(name);
const SOURCE_PROJECT = resolve(opt("--project", join(BRIDGE, "project")));
const GUI_DIR = resolve(opt("--gui-dir", join(repoRoot, "target/task792-gui")));
const OUT = resolve(opt("--out", join(BRIDGE, "resultados-792.json")));
const startedAt = new Date().toISOString();
const startedMs = Date.now();

const EDIT = {
  scene: "nivel-1",
  entity: "pickup_1",
  component: "editor.Transform2D",
  field: "translation.x",
  from: -180,
  to: -172,
};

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
function allResults(stdout) {
  return stdout
    .split("\n")
    .filter((l) => l.startsWith("RESULT "))
    .map((line) => {
      const fields = {};
      for (const part of line.slice("RESULT ".length).split(" ")) {
        const i = part.indexOf("=");
        if (i > 0) fields[part.slice(0, i)] = part.slice(i + 1);
      }
      return { line, ...fields };
    });
}
const traceLines = (stdout) =>
  stdout
    .split("\n")
    .filter((l) => l.startsWith("tick=") || l.startsWith("restart"));
const tickLines = (lines) => lines.filter((l) => l.startsWith("tick="));
const intTicks = (r) => {
  const n = Number.parseInt(r?.ticks ?? "", 10);
  return Number.isFinite(n) ? n : null;
};
const scorePair = (s) => {
  const m = String(s ?? "").match(/^(\d+)\/(\d+)$/);
  return m ? [Number(m[1]), Number(m[2])] : null;
};
function tracePlayer(line, axis) {
  const m = line.match(/player=\(([^,]+),([^)]+)\)/);
  if (!m) return null;
  const v = Number(axis === "x" ? m[1] : m[2]);
  return Number.isFinite(v) ? v : null;
}
const traceX = (l) => tracePlayer(l, "x");
const traceY = (l) => tracePlayer(l, "y");
function traceScore(line) {
  const m = line.match(/score=(\d+)\/(\d+)/);
  return m ? [Number(m[1]), Number(m[2])] : null;
}
function observedFacts(result, traces) {
  const ticks = tickLines(traces);
  let apex = null;
  let pickupEvents = 0;
  let prev = null;
  let finalScore = null;
  for (const l of ticks) {
    const y = traceY(l);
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
    declared !== null &&
    declared > 0 &&
    ticks.length === declared &&
    finalScore !== null &&
    finalScore[0] === finalScore[1] &&
    pickupEvents >= (pair ? pair[1] : 0);
  return {
    declared_outcome: result?.outcome ?? null,
    declared_score: result?.score ?? null,
    declared_ticks: declared,
    trace_tick_lines: ticks.length,
    trace_consumed: traceConsumed,
    pickup_contact_events: pickupEvents,
    apex_y: apex,
    victory_observed: Boolean(declaredWin && traceConsumed),
  };
}

/* Load snapshot: stable entity ids with Transform2D translation
 * and PlatformCollider values, hashed from the exact scene bytes
 * a route loads (590/599 AC4 surface, reused as checkpoint
 * identity here). */
function loadSnapshot(scenePath) {
  const doc = JSON.parse(readFileSync(scenePath, "utf8"));
  const byId = {};
  for (const e of [...doc.entities].sort((a, b) =>
    String(a.id).localeCompare(String(b.id)),
  )) {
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
  a.entity_ids
    .filter((id) => JSON.stringify(a.byId[id]) !== JSON.stringify(b.byId[id]))
    .concat(b.entity_ids.filter((id) => !(id in a.byId)))
    .sort();

function canonicalStringify(value) {
  if (Array.isArray(value))
    return `[${value.map(canonicalStringify).join(",")}]`;
  if (value && typeof value === "object") {
    return `{${Object.keys(value)
      .sort()
      .map((k) => `${JSON.stringify(k)}:${canonicalStringify(value[k])}`)
      .join(",")}}`;
  }
  return JSON.stringify(value);
}
/* Semantic entity comparison: components keyed by type_id with
 * canonical (key-sorted) values; entity order ignored. */
function semanticEntityDiff(docA, docB) {
  const byId = (doc) => {
    const map = new Map();
    for (const e of doc.entities ?? []) {
      const comps = {};
      for (const c of e.components ?? []) comps[c.type_id] = c.values ?? null;
      map.set(e.id, comps);
    }
    return map;
  };
  const a = byId(docA);
  const b = byId(docB);
  const ids = [...new Set([...a.keys(), ...b.keys()])].sort();
  return ids.filter(
    (id) =>
      canonicalStringify(a.get(id) ?? null) !==
      canonicalStringify(b.get(id) ?? null),
  );
}
/* The GUI save materializes Sprite2D schema defaults
 * (material_edge_width/intensity/preset/threshold) that the
 * authored/agent files omit. Equivalence beyond those defaults
 * is the stronger semantic check; the raw diff is still recorded. */
function stripMaterialDefaults(doc) {
  const copy = JSON.parse(JSON.stringify(doc));
  for (const e of copy.entities ?? []) {
    for (const c of e.components ?? []) {
      if (c.type_id === "editor.Sprite2D" && c.values) {
        for (const k of Object.keys(c.values)) {
          if (k.startsWith("material_")) delete c.values[k];
        }
      }
    }
  }
  return copy;
}
function sceneFacts(scenePath) {
  const doc = JSON.parse(readFileSync(scenePath, "utf8"));
  const typeIds = new Set();
  const byId = {};
  for (const e of doc.entities ?? []) {
    let t = null;
    let col = null;
    let name = null;
    for (const c of e.components ?? []) {
      typeIds.add(c.type_id);
      if (c.type_id === "editor.Transform2D") t = c.values?.translation ?? null;
      if (c.type_id === "game.PlatformCollider") col = c.values ?? null;
      if (c.type_id === "editor.Name") name = c.values?.name ?? null;
    }
    byId[e.id] = {
      t,
      col,
      name,
      typeIds: (e.components ?? []).map((c) => c.type_id),
    };
  }
  const standingY = (id) => {
    const e = byId[id];
    if (!e?.t || !e?.col) return null;
    return e.t.y + e.col.half_height + 16;
  };
  const platformIds = Object.keys(byId).filter(
    (id) => id.startsWith("platform_") && byId[id].col,
  );
  return {
    doc,
    byId,
    typeIds: [...typeIds].sort(),
    playerSpawn: byId.player?.t ?? null,
    groundStandingY: standingY("ground"),
    platformStandingYs: platformIds.map(standingY).filter((v) => v !== null),
    hasPlatforms: platformIds.length > 0,
    enemyPresent: Boolean(byId.enemy?.typeIds.includes("game.EnemyPatrol")),
    pickupCount: Object.keys(byId).filter((id) => id.startsWith("pickup_"))
      .length,
    hasAnimation: [...typeIds].some((t) => /anim/i.test(t)),
    hasAudio: [...typeIds].some((t) => /audio|sound/i.test(t)),
  };
}

/* ---------- setup ---------- */
const catalog = JSON.parse(
  readFileSync(join(SOURCE_PROJECT, "campana.json"), "utf8"),
);
const levelIds = catalog.levels.map((l) => l.id);
const BIN = {
  play_scene:
    process.env.PLAY_SCENE_BIN ?? join(repoRoot, "target/debug/play-scene"),
  play_window:
    process.env.PLAY_WINDOW_BIN ?? join(repoRoot, "target/debug/play-window"),
  scene_cli:
    process.env.EDITOR_SCENE_CLI ??
    join(repoRoot, "target/debug/editor-scene-cli"),
  package_verification:
    process.env.PACKAGE_VERIFICATION_BIN ??
    join(repoRoot, "target/debug/package-verification"),
};
const buildCliCandidate =
  process.env.BEVY2D_BUILD_CLI ??
  join(repoRoot, "target/debug/editor-build-cli");
for (const [name, p] of Object.entries(BIN)) {
  if (!existsSync(p)) {
    console.error(
      `validar-792: falta ${name} en ${p}\ncompila: bld rust cargo build -p editor-bevy --bin play-scene --bin play-window --bin editor-scene-cli && bld rust cargo build -p editor-application --bin editor-build-cli -p gameplay-runtime --bin package-verification`,
    );
    process.exit(2);
  }
}
const OWN_WORK = !has("--work");
mkdirSync(join(repoRoot, "target"), { recursive: true });
const WORK = resolve(
  opt("--work", mkdtempSync(join(repoRoot, "target/task792-"))),
);
mkdirSync(WORK, { recursive: true });
const cleanup = () => {
  if (OWN_WORK && !has("--keep"))
    rmSync(WORK, { recursive: true, force: true });
};
process.on("exit", cleanup);

const evidence = {
  tool: "scripts/validar-campana-792.mjs",
  task: "TASK-792",
  started_at: startedAt,
  git_head: null,
  source_project: SOURCE_PROJECT,
  binaries: {},
  edit: EDIT,
  agent_edit: null,
  gui_edit: null,
  package: null,
  levels: {},
  chain: null,
  restore: null,
  deliberate_failure: null,
  rust_report: null,
  verdict: "fail",
  hard_failures: [],
};
{
  const g = run("git", ["rev-parse", "--short", "HEAD"]);
  evidence.git_head = g.exit === 0 ? g.stdout.trim() : "unknown";
  for (const [name, p] of Object.entries(BIN)) {
    evidence.binaries[name] = { path: p, sha256: sha256File(p) };
  }
  evidence.binaries.editor_build_cli = existsSync(buildCliCandidate)
    ? { path: buildCliCandidate, sha256: sha256File(buildCliCandidate) }
    : {
        path: buildCliCandidate,
        sha256: null,
        note: "ausente; export-game.sh usará cargo run",
      };
}
const hardFail = (where, detail) =>
  evidence.hard_failures.push({ where, detail });
const levelSceneSrc = (dir, id) => join(dir, "scenes", `${id}.scene.json`);
const levelScriptSrc = (dir, id) => join(dir, "scripts", `${id}.win.txt`);

/* ---------- AC1 agent route: revision-guarded CLI edit ---------- */
const AGENT_COPY = join(WORK, "agentcopy");
cpSync(SOURCE_PROJECT, AGENT_COPY, { recursive: true });
const sourceSceneSha = {};
for (const id of levelIds)
  sourceSceneSha[id] = sha256File(levelSceneSrc(SOURCE_PROJECT, id));
{
  const sceneRel = `scenes/${EDIT.scene}.scene.json`;
  const getRun = run(BIN.scene_cli, [
    "get",
    "--project-dir",
    AGENT_COPY,
    "--path",
    sceneRel,
  ]);
  let getJson = null;
  try {
    getJson = JSON.parse(getRun.stdout);
  } catch {
    /* asserted below */
  }
  const revBefore = getJson?.revision ?? null;
  const setRun = revBefore
    ? run(BIN.scene_cli, [
        "component-set-field",
        "--project-dir",
        AGENT_COPY,
        "--path",
        sceneRel,
        "--entity-id",
        EDIT.entity,
        "--type-id",
        EDIT.component,
        "--field-path",
        EDIT.field,
        `--value=${EDIT.to}`,
        "--expected-revision",
        revBefore,
      ])
    : null;
  let setJson = null;
  try {
    setJson = JSON.parse(setRun?.stdout ?? "");
  } catch {
    /* asserted below */
  }
  const fileShaAfter = sha256File(levelSceneSrc(AGENT_COPY, EDIT.scene));
  const entityRun = run(BIN.scene_cli, [
    "entity-get",
    "--project-dir",
    AGENT_COPY,
    "--path",
    sceneRel,
    "--id",
    EDIT.entity,
  ]);
  let xAfter = null;
  try {
    const docEntity = JSON.parse(entityRun.stdout);
    const comp = (
      docEntity.entity?.components ??
      docEntity.components ??
      []
    ).find((c) => c.type_id === EDIT.component);
    xAfter = comp?.values?.translation?.x ?? null;
  } catch {
    /* asserted below */
  }
  const ok =
    getRun.exit === 0 &&
    setRun?.exit === 0 &&
    setJson?.ok === true &&
    Number(setJson?.old_value) === EDIT.from &&
    setJson?.revision === fileShaAfter &&
    xAfter === EDIT.to &&
    fileShaAfter !== sourceSceneSha[EDIT.scene];
  evidence.agent_edit = {
    route: "agent (editor-scene-cli component-set-field, SceneService)",
    copy: AGENT_COPY,
    revision_before: revBefore,
    revision_after: setJson?.revision ?? null,
    old_value: setJson?.old_value ?? null,
    value_after: xAfter,
    scene_sha256_before: sourceSceneSha[EDIT.scene],
    scene_sha256_after: fileShaAfter,
    get_exit: getRun.exit,
    set_exit: setRun?.exit ?? null,
    status: ok ? "pass" : "fail",
    detail: ok
      ? `revisión ${short(revBefore)} -> ${short(fileShaAfter)}; ${EDIT.entity}.${EDIT.field} ${EDIT.from} -> ${EDIT.to}`
      : `get=${getRun.exit} set=${setRun?.exit} old=${setJson?.old_value} x_after=${xAfter} rev_match=${setJson?.revision === fileShaAfter}`,
  };
  if (!ok) hardFail("agent_edit", evidence.agent_edit.detail);
  console.log(
    `validar-792 agent-edit: ${evidence.agent_edit.status} ${evidence.agent_edit.detail}`,
  );
}

/* ---------- AC1 GUI route: equivalence over GUI evidence ---------- */
{
  const guiEvidencePath = join(GUI_DIR, "task792-gui-evidence.json");
  if (!existsSync(guiEvidencePath)) {
    evidence.gui_edit = {
      route: "gui (Playwright Inspector spec)",
      status: "not_run",
      cause: `sin evidencia GUI en ${guiEvidencePath}; ejecuta: cd frontend && npx playwright test tests/task792-gravedad-edit.spec.ts --config=playwright.task792.config.ts`,
    };
    console.log(`validar-792 gui-edit: not_run (sin ${guiEvidencePath})`);
  } else {
    let guiEv = null;
    try {
      guiEv = JSON.parse(readFileSync(guiEvidencePath, "utf8"));
    } catch {
      /* asserted below */
    }
    const guiScenePath = guiEv?.exported_scene_file
      ? join(GUI_DIR, "guicopy", guiEv.exported_scene_file)
      : null;
    const guiSceneExists = Boolean(guiScenePath && existsSync(guiScenePath));
    const agentSnap = loadSnapshot(levelSceneSrc(AGENT_COPY, EDIT.scene));
    let guiSnap = null;
    let snapshotDiff = null;
    let semanticDiff = null;
    let semanticDiffBeyondDefaults = null;
    if (guiSceneExists) {
      guiSnap = loadSnapshot(guiScenePath);
      snapshotDiff = diffSnapshotIds(agentSnap, guiSnap);
      const agentDoc = JSON.parse(
        readFileSync(levelSceneSrc(AGENT_COPY, EDIT.scene), "utf8"),
      );
      const guiDoc = JSON.parse(readFileSync(guiScenePath, "utf8"));
      semanticDiff = semanticEntityDiff(agentDoc, guiDoc);
      semanticDiffBeyondDefaults = semanticEntityDiff(
        stripMaterialDefaults(agentDoc),
        stripMaterialDefaults(guiDoc),
      );
    }
    const editMatches =
      guiEv?.edit?.scene === EDIT.scene &&
      guiEv?.edit?.entity === EDIT.entity &&
      guiEv?.edit?.from === EDIT.from &&
      guiEv?.edit?.to === EDIT.to;
    const valuesMatch =
      guiEv?.snapshot_x_after === EDIT.to &&
      guiEv?.exported_scene_x === EDIT.to;
    const snapshotEqual = snapshotDiff !== null && snapshotDiff.length === 0;
    const semanticEqual =
      semanticDiffBeyondDefaults !== null &&
      semanticDiffBeyondDefaults.length === 0;
    const ok = Boolean(
      guiEv &&
      editMatches &&
      valuesMatch &&
      guiSceneExists &&
      snapshotEqual &&
      semanticEqual,
    );
    evidence.gui_edit = {
      route:
        "gui (Playwright Inspector spec: hierarchy select + field-translation-x + Ctrl+S + backup export)",
      status: ok ? "pass" : "fail",
      evidence_file: guiEvidencePath,
      exported_scene_file: guiEv?.exported_scene_file ?? null,
      exported_scene_sha256: guiEv?.exported_scene_sha256 ?? null,
      exported_scene_sha256_recomputed: guiSceneExists
        ? sha256File(guiScenePath)
        : null,
      agent_scene_sha256: evidence.agent_edit?.scene_sha256_after ?? null,
      snapshot_x_before: guiEv?.snapshot_x_before ?? null,
      snapshot_x_after: guiEv?.snapshot_x_after ?? null,
      load_snapshot_sha256_agent: agentSnap.sha256,
      load_snapshot_sha256_gui: guiSnap?.sha256 ?? null,
      load_snapshot_diff_entities: snapshotDiff,
      semantic_diff_entities: semanticDiff,
      semantic_diff_beyond_material_defaults: semanticDiffBeyondDefaults,
      detail: ok
        ? `GUI y agente editan el mismo campo al mismo valor; snapshots de carga idénticos; documentos semánticamente idénticos salvo defaults material_* de Sprite2D que el guardado GUI materializa (diff crudo=${(semanticDiff ?? []).join(",") || "ninguno"})`
        : `edit=${editMatches} values=${valuesMatch} scene_exists=${guiSceneExists} snapshot_equal=${snapshotEqual} snapshot_diff=${(snapshotDiff ?? []).join(",")} semantic_diff=${(semanticDiff ?? []).join(",")} beyond_defaults=${(semanticDiffBeyondDefaults ?? []).join(",")}`,
    };
    if (!ok) hardFail("gui_edit", evidence.gui_edit.detail);
    console.log(
      `validar-792 gui-edit: ${evidence.gui_edit.status} snapshot_diff=${(snapshotDiff ?? []).join(",") || "none"} semantic_beyond_defaults=${(semanticDiffBeyondDefaults ?? []).join(",") || "none"}`,
    );
  }
}

/* ---------- package: build + export + extract (new path, no editor) ---------- */
function pickTemplate() {
  const candidates = [
    process.env.PLAY_WINDOW_TEMPLATE,
    BIN.play_window,
    join(repoRoot, "target/release/play-window"),
    join(repoRoot, "target/debug/play-window"),
  ].filter(Boolean);
  for (const c of candidates) {
    if (!existsSync(c)) continue;
    const probe = spawnSync(c, ["--help"], {
      encoding: "utf8",
      timeout: 30_000,
    });
    if ((probe.stdout ?? "").includes("--campaign")) return c;
  }
  return null;
}
let PKG = null;
let PKG_SLUG = null;
let pkgPlayer = null;
const pkgScenePath = (id) => join(PKG, "data/scenes", `${id}.scene.json`);
const pkgScriptPath = (id) => join(PKG, "data/scripts", `${id}.win.txt`);
if (!has("--skip-package")) {
  const template = pickTemplate();
  if (!template) {
    hardFail(
      "package-template",
      "sin plantilla play-window que responda --campaign a --help",
    );
    evidence.package = { status: "fail", cause: "sin plantilla --campaign" };
  } else {
    const buildDir = join(WORK, "build");
    const tarPath = join(WORK, "juego.tar.gz");
    const build = run(
      "bash",
      [
        "scripts/build-game.sh",
        "build",
        "--project-dir",
        AGENT_COPY,
        "--out",
        buildDir,
        "--template",
        template,
      ],
      { timeoutMs: 600_000 },
    );
    const buildInfoPath = join(buildDir, "BUILD-INFO.json");
    if (build.exit !== 0 || !existsSync(buildInfoPath)) {
      hardFail(
        "package-build",
        `exit=${build.exit} tail=${(build.stdout + build.stderr).trim().slice(-400)}`,
      );
      evidence.package = { status: "fail", template, build_exit: build.exit };
    } else {
      const buildInfo = JSON.parse(readFileSync(buildInfoPath, "utf8"));
      PKG_SLUG = buildInfo.executable;
      const env = {
        ...process.env,
        ...(existsSync(buildCliCandidate)
          ? { BEVY2D_BUILD_CLI: buildCliCandidate }
          : {}),
      };
      const exp = run(
        "bash",
        [
          "scripts/export-game.sh",
          "export",
          "--build-dir",
          buildDir,
          "--out",
          tarPath,
        ],
        { timeoutMs: 600_000, env },
      );
      const ver = existsSync(tarPath)
        ? run("bash", ["scripts/export-game.sh", "verify", "--tar", tarPath], {
            timeoutMs: 300_000,
            env,
          })
        : null;
      evidence.package = {
        status: "built",
        template,
        template_sha256: sha256File(template),
        slug: PKG_SLUG,
        build_info_sha256: sha256File(buildInfoPath),
        build_exit: build.exit,
        export_exit: exp.exit,
        verify_exit: ver?.exit ?? null,
        tar_sha256: existsSync(tarPath) ? sha256File(tarPath) : null,
        player_sha256: existsSync(join(buildDir, "player"))
          ? sha256File(join(buildDir, "player"))
          : null,
        start_scene: buildInfo.start_scene ?? null,
        build_info: buildInfo,
      };
      if (exp.exit !== 0 || ver?.exit !== 0) {
        hardFail(
          "package-export",
          `export=${exp.exit} verify=${ver?.exit} tail=${(exp.stdout + exp.stderr).trim().slice(-400)}`,
        );
        evidence.package.status = "fail";
      } else {
        // New route, fresh extraction, spaces in the path; the
        // player runs from here with cwd at the package root and
        // no editor involved anywhere in this section.
        const extractRoot = join(WORK, "extract pkg (792)");
        mkdirSync(extractRoot, { recursive: true });
        const untar = run("tar", ["-xzf", tarPath, "-C", extractRoot], {
          timeoutMs: 300_000,
        });
        const findInfo = (dir, depth) => {
          if (depth > 3) return null;
          for (const e of readdirSync(dir, { withFileTypes: true })) {
            const p = join(dir, e.name);
            if (e.isFile() && e.name === "BUILD-INFO.json") return dir;
            if (e.isDirectory()) {
              const f = findInfo(p, depth + 1);
              if (f) return f;
            }
          }
          return null;
        };
        PKG = untar.exit === 0 ? findInfo(extractRoot, 0) : null;
        if (!PKG) {
          hardFail(
            "package-extract",
            `tar exit=${untar.exit} tail=${untar.stderr.slice(-300)}`,
          );
          evidence.package.status = "fail";
        } else {
          pkgPlayer = join(PKG, "player");
          evidence.package.status = "extracted";
          evidence.package.extracted_root = PKG;
          evidence.package.extracted_player_sha256 = sha256File(pkgPlayer);
          evidence.package.packaged_scene_sha256 = {};
          for (const id of levelIds) {
            evidence.package.packaged_scene_sha256[id] = sha256File(
              pkgScenePath(id),
            );
          }
          const editedInPackage =
            evidence.package.packaged_scene_sha256[EDIT.scene] ===
              evidence.agent_edit?.scene_sha256_after &&
            evidence.package.packaged_scene_sha256[EDIT.scene] !==
              sourceSceneSha[EDIT.scene];
          evidence.package.modified_revision_in_package = editedInPackage;
          if (!editedInPackage) {
            hardFail(
              "package-revision",
              `nivel-1 empaquetado sha=${short(evidence.package.packaged_scene_sha256[EDIT.scene])} agente=${short(evidence.agent_edit?.scene_sha256_after)} pristine=${short(sourceSceneSha[EDIT.scene])}`,
            );
          }
          // Win scripts: record shipped vs copied-in (never mix).
          const shippedDir = join(PKG, "data/scripts");
          const shipped = existsSync(shippedDir)
            ? readdirSync(shippedDir).sort()
            : [];
          evidence.package.scripts_shipped = shipped;
          if (shipped.length === 0) {
            cpSync(join(AGENT_COPY, "scripts"), shippedDir, {
              recursive: true,
            });
            evidence.package.scripts_copied = readdirSync(shippedDir)
              .sort()
              .map((f) => ({
                file: `data/scripts/${f}`,
                sha256: sha256File(join(shippedDir, f)),
                matches_edited_copy:
                  sha256File(join(shippedDir, f)) ===
                  sha256File(join(AGENT_COPY, "scripts", f)),
              }));
            if (
              !evidence.package.scripts_copied.every(
                (s) => s.matches_edited_copy,
              )
            ) {
              hardFail(
                "package-scripts",
                "scripts copiados no coinciden con la copia editada",
              );
            }
          } else {
            evidence.package.scripts_copied = [];
          }
          console.log(
            `validar-792 package: extracted=${PKG} edited_in_package=${editedInPackage} scripts_shipped=${shipped.length}`,
          );
        }
      }
    }
  }
} else {
  evidence.package = { status: "not_run", cause: "--skip-package" };
}

/* ---------- Rust domain adapter helpers ---------- */
function rustEvaluate(facts, tag) {
  const inputPath = join(WORK, `facts-${tag}.json`);
  writeFileSync(inputPath, JSON.stringify(facts, null, 2) + "\n");
  const r = run(BIN.package_verification, ["evaluate", "--input", inputPath]);
  let report = null;
  try {
    report = JSON.parse(r.stdout);
  } catch {
    /* asserted below */
  }
  if (r.exit !== 0 || !report) {
    hardFail(
      `rust-evaluate-${tag}`,
      `exit=${r.exit} stderr=${r.stderr.trim().slice(-200)}`,
    );
    return null;
  }
  return report;
}
function rustSaveCheckpoint(perGameDir) {
  const r = run(BIN.package_verification, [
    "save-checkpoint",
    "--dir",
    perGameDir,
    "--game-id",
    "lumi-gravedad",
    "--campaign",
    "lumi-gravedad",
  ]);
  try {
    return JSON.parse(r.stdout);
  } catch {
    return null;
  }
}
function rustCompare(expected, actual, tag) {
  const expPath = join(WORK, `cmp-${tag}-expected.json`);
  const actPath = join(WORK, `cmp-${tag}-actual.json`);
  writeFileSync(expPath, JSON.stringify(expected) + "\n");
  writeFileSync(actPath, JSON.stringify(actual) + "\n");
  const r = run(BIN.package_verification, [
    "compare-checkpoints",
    "--expected",
    expPath,
    "--actual",
    actPath,
  ]);
  try {
    return JSON.parse(r.stdout);
  } catch {
    return null;
  }
}

/* ---------- per-level probes over the player under test ---------- */
const usePkg = Boolean(PKG && pkgPlayer);
const playerBin = usePkg ? pkgPlayer : BIN.play_window;
const runCwd = usePkg ? PKG : repoRoot;
const routeLabel = usePkg
  ? "paquete extraído (sin editor)"
  : "dev play-window (--skip-package)";
const ev = (aspect, status, detail) => ({ aspect, status, detail });
const probeResults = {}; // id -> {win, defeat, restart}
for (const id of levelIds) {
  const scene = usePkg ? pkgScenePath(id) : levelSceneSrc(AGENT_COPY, id);
  const script = usePkg ? pkgScriptPath(id) : levelScriptSrc(AGENT_COPY, id);
  const winRun = run(
    playerBin,
    ["--headless", "--scene", scene, "--script", script, "--trace"],
    { cwd: runCwd, timeoutMs: 300_000 },
  );
  const winResult = parseResult(winRun.stdout);
  const winTraces = traceLines(winRun.stdout);
  const defeatRun = run(
    playerBin,
    [
      "--headless",
      "--scene",
      scene,
      "--inputs",
      Array(160).fill("R").join(","),
    ],
    { cwd: runCwd, timeoutMs: 300_000 },
  );
  const defeatResult = parseResult(defeatRun.stdout);
  const restartRun = run(
    playerBin,
    [
      "--headless",
      "--scene",
      scene,
      "--trace",
      "--inputs",
      [...Array(8).fill("R"), "RESTART", "R", "R"].join(","),
    ],
    { cwd: runCwd, timeoutMs: 300_000 },
  );
  const restartResult = parseResult(restartRun.stdout);
  const restartStdoutLines = restartRun.stdout.split("\n");
  const restartIdx = restartStdoutLines.findIndex((l) =>
    l.startsWith("restart"),
  );
  const postRestartTick =
    restartIdx >= 0
      ? (restartStdoutLines
          .slice(restartIdx + 1)
          .find((l) => l.startsWith("tick=")) ?? null)
      : null;
  probeResults[id] = {
    win: {
      exit: winRun.exit,
      result: winResult,
      traces: winTraces,
      facts: observedFacts(winResult, winTraces),
    },
    defeat: { exit: defeatRun.exit, result: defeatResult },
    restart: {
      exit: restartRun.exit,
      result: restartResult,
      restartSeen: restartIdx >= 0,
      postTick: postRestartTick,
      postX: postRestartTick ? traceX(postRestartTick) : null,
      postScore: postRestartTick ? traceScore(postRestartTick) : null,
    },
  };
  console.log(
    `validar-792 ${id} (${routeLabel}): win=${probeResults[id].win.facts.victory_observed} defeat=${defeatResult?.outcome ?? "none"} restart_seen=${restartIdx >= 0}`,
  );
}

/* ---------- in-engine campaign chain + save (packaged only) ---------- */
let chainInfo = null;
if (usePkg) {
  const saveBase = join(WORK, "save-chain");
  const chainRun = run(
    pkgPlayer,
    [
      "--campaign",
      join(PKG, "data/campana.json"),
      "--headless",
      "--new-game",
      "--save-dir",
      saveBase,
    ],
    { cwd: PKG, timeoutMs: 600_000 },
  );
  const results = allResults(chainRun.stdout);
  const advances = chainRun.stdout
    .split("\n")
    .filter((l) => l.startsWith("CAMPAIGN_ADVANCE")).length;
  const completeLine =
    chainRun.stdout
      .split("\n")
      .find((l) => l.startsWith("CAMPAIGN_COMPLETE")) ?? null;
  const chainOk =
    chainRun.exit === 0 &&
    results.length === levelIds.length &&
    results.every(
      (r) =>
        r.outcome === "win" &&
        (intTicks(r) ?? 0) > 0 &&
        (() => {
          const p = scorePair(r.score);
          return Boolean(p && p[0] === p[1]);
        })(),
    ) &&
    advances === levelIds.length - 1 &&
    completeLine !== null;
  chainInfo = {
    exit: chainRun.exit,
    results: results.map((r) => r.line),
    advances,
    complete: completeLine,
    ok: chainOk,
    saveBase,
    perLevelMatchesProbe:
      results.length === levelIds.length &&
      results.every(
        (r, i) =>
          `outcome=${r.outcome} score=${r.score} ticks=${r.ticks}` ===
          `outcome=${probeResults[levelIds[i]].win.result?.outcome} score=${probeResults[levelIds[i]].win.result?.score} ticks=${probeResults[levelIds[i]].win.result?.ticks}`,
      ),
  };
  evidence.chain = chainInfo;
  if (!chainOk) {
    hardFail(
      "campaign-chain",
      `exit=${chainRun.exit} results=${results.length} advances=${advances} complete=${completeLine}`,
    );
  }
  console.log(
    `validar-792 chain: ok=${chainOk} results=${results.length} advances=${advances}`,
  );
}

/* ---------- AC3 restore after process restart ---------- */
let restoreInfo = null;
let saveCheckpointAfterChain = null;
let saveCompare = null;
if (usePkg && chainInfo) {
  const perGameDir = join(chainInfo.saveBase, "lumi-gravedad");
  const loaded1 = rustSaveCheckpoint(perGameDir);
  saveCheckpointAfterChain = loaded1;
  // New process, same save dir, resume at nivel-5, no --new-game.
  const resumeRun = run(
    pkgPlayer,
    [
      "--campaign",
      join(PKG, "data/campana.json"),
      "--headless",
      "--from",
      "nivel-5",
      "--save-dir",
      chainInfo.saveBase,
    ],
    { cwd: PKG, timeoutMs: 600_000 },
  );
  const resumeResults = allResults(resumeRun.stdout);
  const resumeAdvances = resumeRun.stdout
    .split("\n")
    .filter((l) => l.startsWith("CAMPAIGN_ADVANCE")).length;
  const resumeComplete =
    resumeRun.stdout
      .split("\n")
      .find((l) => l.startsWith("CAMPAIGN_COMPLETE")) ?? null;
  const loaded2 = rustSaveCheckpoint(perGameDir);
  saveCompare =
    loaded1 && loaded2
      ? rustCompare(loaded1.checkpoint, loaded2.checkpoint, "save")
      : null;
  const snap5 = loadSnapshot(pkgScenePath("nivel-5"));
  const level5CheckpointFrom = (resultLine) => {
    const r = allResults(resultLine ?? "")[0] ?? null;
    return r
      ? {
          level_id: "nivel-5",
          scene_sha256: evidence.package.packaged_scene_sha256["nivel-5"],
          load_snapshot_sha256: snap5.sha256,
          score: r.score ?? null,
          outcome: r.outcome ?? null,
        }
      : null;
  };
  // Chain RESULT lines are in catalog order; nivel-5 is index 4.
  const level5FromChain = level5CheckpointFrom(chainInfo.results[4] ?? "");
  const level5FromResume = level5CheckpointFrom(resumeResults[0]?.line ?? "");
  const level5Compare =
    level5FromChain && level5FromResume
      ? rustCompare(level5FromChain, level5FromResume, "nivel5")
      : null;
  // Observed runner semantics (2026-12-30 run): --from nivel-5
  // opens a NEW process at nivel-5 and replays only that scene;
  // nivel-6..8 are already recorded in the loaded save, so the
  // runner completes without re-advancing through them
  // (1 RESULT, 0 advances, CAMPAIGN_COMPLETE 8/8). The mechanics
  // check pins exactly that: first RESULT is the nivel-5 win,
  // advances == results-1, campaign complete.
  const firstIsNivel5 =
    resumeResults.length > 0 &&
    // The extraction path contains spaces, so the space-split
    // `scene=` field truncates; the raw RESULT line is the source.
    String(resumeResults[0].line ?? "").endsWith("nivel-5.scene.json") &&
    resumeResults[0].outcome === "win" &&
    (() => {
      const p = scorePair(resumeResults[0].score);
      return Boolean(p && p[0] === p[1]);
    })();
  const resumeMechanicsOk =
    resumeRun.exit === 0 &&
    resumeResults.length >= 1 &&
    firstIsNivel5 &&
    resumeAdvances === resumeResults.length - 1 &&
    resumeComplete !== null;
  restoreInfo = {
    route:
      "nuevo proceso packaged --from nivel-5 sobre el mismo --save-dir (sin --new-game)",
    save_checkpoint_after_chain: loaded1,
    save_checkpoint_after_resume: loaded2,
    save_compare: saveCompare,
    resume: {
      exit: resumeRun.exit,
      results: resumeResults.map((r) => r.line),
      advances: resumeAdvances,
      complete: resumeComplete,
      mechanics_ok: resumeMechanicsOk,
    },
    nivel5_checkpoint_chain: level5FromChain,
    nivel5_checkpoint_resume: level5FromResume,
    nivel5_compare: level5Compare,
  };
  restoreInfo.status =
    resumeMechanicsOk &&
    saveCompare?.status === "pass" &&
    level5Compare?.status === "pass" &&
    loaded1?.source &&
    loaded1.source !== "fresh"
      ? "pass"
      : "fail";
  evidence.restore = restoreInfo;
  if (restoreInfo.status !== "pass") {
    hardFail(
      "restore",
      `mechanics=${resumeMechanicsOk} save_compare=${JSON.stringify(saveCompare)} nivel5_compare=${JSON.stringify(level5Compare)} source=${loaded1?.source}`,
    );
  }
  console.log(
    `validar-792 restore: ${restoreInfo.status} save_compare=${saveCompare?.status} nivel5_compare=${level5Compare?.status}`,
  );
} else {
  evidence.restore = {
    status: "not_run",
    cause: usePkg
      ? "sin cadena de campaña ejecutada"
      : "--skip-package o sin paquete: restauración no ejercitada",
  };
  console.log(`validar-792 restore: not_run (${evidence.restore.cause})`);
}

/* ---------- assemble per-level facts for the Rust domain ---------- */
const audioAssets = [];
{
  const scan = (dir) => {
    if (!existsSync(dir)) return;
    for (const e of readdirSync(dir, { withFileTypes: true })) {
      const p = join(dir, e.name);
      if (e.isDirectory()) scan(p);
      else if (/\.(wav|mp3|ogg|flac|m4a)$/i.test(e.name)) audioAssets.push(p);
    }
  };
  scan(join(AGENT_COPY, "resources"));
  scan(join(AGENT_COPY, "audio"));
}
const NOT_RUN_CAMERA =
  "la traza headless del paquete no publica cámara; su observación es de ventana (TASK-638, separada)";
const NOT_RUN_HUD =
  "el marcador score de la traza es el dato, no el HUD renderizado; ventana no ejercitada (TASK-638)";
const NOT_RUN_PAUSE =
  "la pausa (P, Time<Virtual>) es de ventana; los tokens headless no incluyen PAUSE y la interacción de ventana es NOT_RUN en este host/ruta";
const factsByLevel = [];
for (let idx = 0; idx < levelIds.length; idx++) {
  const id = levelIds[idx];
  const scene = usePkg ? pkgScenePath(id) : levelSceneSrc(AGENT_COPY, id);
  const sf = sceneFacts(scene);
  const snap = loadSnapshot(scene);
  const probe = probeResults[id];
  const facts = [];
  const add = (aspect, status, detail) =>
    facts.push(ev(aspect, status, detail));

  // victory + collectibles from the win probe trace.
  const wf = probe.win.facts;
  add(
    "victory",
    probe.win.exit === 0 && wf.victory_observed ? "pass" : "fail",
    `${routeLabel}: exit=${probe.win.exit} declared=${wf.declared_outcome}/${wf.declared_score} ticks=${wf.declared_ticks} trace_lines=${wf.trace_tick_lines} trace_consumed=${wf.trace_consumed}`,
  );
  const pair = scorePair(probe.win.result?.score);
  add(
    "collectibles",
    wf.victory_observed &&
      wf.pickup_contact_events >= sf.pickupCount &&
      pair?.[1] === sf.pickupCount
      ? "pass"
      : "fail",
    `contactos por incrementos de score en traza=${wf.pickup_contact_events} de ${sf.pickupCount} autorados (score declarado ${probe.win.result?.score ?? "—"})`,
  );
  // jump.
  const spawnY = sf.playerSpawn?.y ?? -240;
  const jumpOk = wf.apex_y !== null && wf.apex_y > spawnY + 80;
  add(
    "jump",
    jumpOk ? "pass" : "fail",
    `apex_y=${wf.apex_y} (spawn y=${spawnY}; umbral spawn+80)`,
  );
  // platforms.
  if (!sf.hasPlatforms) {
    add(
      "platforms",
      "absent",
      "sin plataformas flotantes autoradas en la escena (hipótesis solo-suelo del nivel)",
    );
  } else {
    const ys = tickLines(probe.win.traces)
      .map(traceY)
      .filter((v) => v !== null);
    const landings = ys.filter((y) =>
      sf.platformStandingYs.some((py) => Math.abs(y - py) < 0.01),
    ).length;
    add(
      "platforms",
      landings > 0 ? "pass" : "fail",
      `ticks en origen de pie de plataforma=${landings} (orígenes=[${sf.platformStandingYs.join(",")}])`,
    );
  }
  // enemy contact + defeat from the walk-right probe.
  const defeatOk =
    probe.defeat.exit === 1 &&
    probe.defeat.result?.outcome === "lose_enemy" &&
    (intTicks(probe.defeat.result) ?? 0) > 0;
  if (!sf.enemyPresent) {
    add(
      "enemy_contact",
      "absent",
      "sin entidad enemy con game.EnemyPatrol en la escena",
    );
    add(
      "defeat",
      "absent",
      "sin enemigo autorado: derrota por contacto no aplica a este nivel",
    );
  } else {
    add(
      "enemy_contact",
      defeatOk ? "pass" : "fail",
      `enemy game.EnemyPatrol presente; sonda R*160: exit=${probe.defeat.exit} ${probe.defeat.result?.outcome ?? "sin RESULT"} ticks=${intTicks(probe.defeat.result)}`,
    );
    add(
      "defeat",
      defeatOk ? "pass" : "fail",
      `outcome=lose_enemy por contacto tras caminar a la derecha (exit=${probe.defeat.exit}, ticks=${intTicks(probe.defeat.result)})`,
    );
  }
  // restart.
  const spawnX = sf.playerSpawn?.x ?? null;
  const positionRestored =
    probe.restart.postX !== null &&
    spawnX !== null &&
    probe.restart.postX >= spawnX - 2 &&
    probe.restart.postX <= spawnX + 50;
  const restartOk =
    probe.restart.exit === 2 &&
    probe.restart.restartSeen &&
    (intTicks(probe.restart.result) ?? 0) > 0 &&
    positionRestored;
  add(
    "restart",
    restartOk ? "pass" : "fail",
    `línea restart=${probe.restart.restartSeen} post_x=${probe.restart.postX} spawn_x=${spawnX} post_score=${probe.restart.postScore ? `${probe.restart.postScore[0]}/${probe.restart.postScore[1]}` : "—"} exit=${probe.restart.exit}`,
  );
  // transition (in-engine chain; unexecuted without package).
  if (usePkg && chainInfo) {
    const advanced = idx < chainInfo.advances;
    const completed =
      idx === levelIds.length - 1 && chainInfo.complete !== null;
    add(
      "transition",
      advanced || completed ? "pass" : "fail",
      advanced
        ? `CAMPAIGN_ADVANCE tras la victoria de ${id} en la cadena empaquetada`
        : completed
          ? `CAMPAIGN_COMPLETE=8/8 tras la victoria de ${id} (último nivel)`
          : `sin avance tras ${id} (results=${chainInfo.results.length} advances=${chainInfo.advances})`,
    );
  } else {
    add(
      "transition",
      "not_run",
      "cadena in-engine no ejecutada (ruta de paquete ausente o --skip-package)",
    );
  }
  // save (campaign checkpoint after chain + restore compare).
  if (usePkg && saveCheckpointAfterChain) {
    const inSave = (
      saveCheckpointAfterChain.checkpoint?.completed_level_ids ?? []
    ).includes(id);
    const sourceOk =
      saveCheckpointAfterChain.source &&
      saveCheckpointAfterChain.source !== "fresh";
    const restoreStatus = restoreInfo?.save_compare?.status ?? "not_run";
    const status =
      inSave && sourceOk && restoreStatus === "pass"
        ? "pass"
        : inSave && sourceOk
          ? "not_run"
          : "fail";
    add(
      "save",
      status,
      `checkpoint Rust tras la cadena: source=${saveCheckpointAfterChain.source} contiene ${id}=${inSave}; comparación tras reiniciar proceso=${restoreStatus}`,
    );
  } else {
    add(
      "save",
      "not_run",
      "sin paquete/cadena: guardado de campaña no ejercitado",
    );
  }
  // camera / hud / pause: headless packaged route cannot observe.
  add("camera", "not_run", NOT_RUN_CAMERA);
  add("hud", "not_run", NOT_RUN_HUD);
  add("pause", "not_run", NOT_RUN_PAUSE);
  // animation / sound absences from the authored scene.
  if (!sf.hasAnimation) {
    add(
      "animation",
      "absent",
      `sin componentes de animación en la escena (tipos autorados: ${sf.typeIds.join(",")})`,
    );
  } else {
    add(
      "animation",
      "not_run",
      "animación autorada presente pero la traza del paquete no la publica",
    );
  }
  if (!sf.hasAudio && audioAssets.length === 0) {
    add(
      "sound",
      "absent",
      "sin activos de audio en el proyecto y sin componentes de audio en la escena (la campaña gravedad no embarca WAVs)",
    );
  } else {
    add(
      "sound",
      "not_run",
      `audio presente (componentes=${sf.hasAudio}, assets=${audioAssets.length}) pero sin escucha acreditada en esta ruta (TASK-640 aparte)`,
    );
  }

  for (const f of facts) {
    if (f.status === "fail") hardFail(`${id}/${f.aspect}`, f.detail);
  }
  factsByLevel.push({ level_id: id, evidence: facts });
  evidence.levels[id] = {
    route: routeLabel,
    scene_path: scene,
    scene_sha256: sha256File(scene),
    load_snapshot_sha256: snap.sha256,
    load_snapshot_entities: snap.entity_count,
    win: {
      exit: probe.win.exit,
      result: probe.win.result
        ? `outcome=${probe.win.result.outcome} score=${probe.win.result.score} ticks=${probe.win.result.ticks}`
        : null,
      victory_observed: wf.victory_observed,
      apex_y: wf.apex_y,
      pickup_contact_events: wf.pickup_contact_events,
    },
    defeat_probe: {
      exit: probe.defeat.exit,
      outcome: probe.defeat.result?.outcome ?? null,
      ticks: intTicks(probe.defeat.result),
    },
    restart_probe: {
      exit: probe.restart.exit,
      restart_seen: probe.restart.restartSeen,
      post_x: probe.restart.postX,
      spawn_x: spawnX,
      post_score: probe.restart.postScore
        ? `${probe.restart.postScore[0]}/${probe.restart.postScore[1]}`
        : null,
    },
    authored: {
      type_ids: sf.typeIds,
      pickup_count: sf.pickupCount,
      has_platforms: sf.hasPlatforms,
      enemy_present: sf.enemyPresent,
      has_animation_components: sf.hasAnimation,
      has_audio_components: sf.hasAudio,
    },
    facts: Object.fromEntries(
      facts.map((f) => [f.aspect, { status: f.status, detail: f.detail }]),
    ),
  };
  console.log(
    `validar-792 ${id} facts: ${facts.map((f) => `${f.aspect}=${f.status}`).join(" ")}`,
  );
}

/* ---------- AC4 deliberate failure (executed, then evaluated) ---------- */
{
  const mutDir = join(WORK, "mutated");
  mkdirSync(mutDir, { recursive: true });
  const mutScene = join(mutDir, "nivel-3.scene.json");
  const srcScene = usePkg
    ? pkgScenePath("nivel-3")
    : levelSceneSrc(AGENT_COPY, "nivel-3");
  cpSync(srcScene, mutScene);
  const doc = JSON.parse(readFileSync(mutScene, "utf8"));
  for (const e of doc.entities) {
    if (e.id === "pickup_1") {
      for (const c of e.components) {
        if (c.type_id === "editor.Transform2D") c.values.translation.x = -500;
      }
    }
  }
  writeFileSync(mutScene, JSON.stringify(doc, null, 2) + "\n");
  const script = usePkg
    ? pkgScriptPath("nivel-3")
    : levelScriptSrc(AGENT_COPY, "nivel-3");
  const mutRun = run(
    playerBin,
    ["--headless", "--scene", mutScene, "--script", script, "--trace"],
    { cwd: runCwd, timeoutMs: 300_000 },
  );
  const mutResult = parseResult(mutRun.stdout);
  const mutExecuted = mutResult !== null && (intTicks(mutResult) ?? 0) > 0;
  const counterfactual = structuredClone(factsByLevel);
  const n3 = counterfactual.find((l) => l.level_id === "nivel-3");
  const mutDetail = `fallo deliberado ejecutado (${routeLabel}): pickup_1 x=-500 fuera de su plataforma; exit=${mutRun.exit} resultado=${mutResult ? `outcome=${mutResult.outcome} score=${mutResult.score} ticks=${mutResult.ticks}` : "sin RESULT"}`;
  for (const entry of n3.evidence) {
    if (entry.aspect === "victory" || entry.aspect === "collectibles") {
      entry.status = "fail";
      entry.detail = mutDetail;
    }
  }
  const counterfactualReport = rustEvaluate(counterfactual, "counterfactual");
  const nivel3VictoryBefore = factsByLevel
    .find((l) => l.level_id === "nivel-3")
    ?.evidence.find((e) => e.aspect === "victory")?.status;
  const blocked =
    counterfactualReport?.verdict === "fail" && nivel3VictoryBefore === "pass";
  evidence.deliberate_failure = {
    mutated:
      "nivel-3 pickup_1 editor.Transform2D.translation.x -> -500 (fuera de su plataforma)",
    route: routeLabel,
    mutated_exit: mutRun.exit,
    mutated_result: mutResult
      ? `outcome=${mutResult.outcome} score=${mutResult.score} ticks=${mutResult.ticks}`
      : null,
    mutated_executed: mutExecuted,
    nivel3_victory_in_main_run: nivel3VictoryBefore,
    counterfactual_verdict: counterfactualReport?.verdict ?? null,
    counterfactual_counts: counterfactualReport?.counts ?? null,
    blocks_global: blocked,
    status:
      mutExecuted &&
      mutResult?.outcome === "playing" &&
      mutResult?.score === "3/4" &&
      blocked
        ? "pass"
        : "fail",
    detail: mutDetail,
  };
  if (evidence.deliberate_failure.status !== "pass") {
    hardFail(
      "deliberate_failure",
      `${mutDetail}; verdict_contrafactual=${counterfactualReport?.verdict} victoria_local_previa=${nivel3VictoryBefore}`,
    );
  }
  console.log(
    `validar-792 deliberate-failure: ${evidence.deliberate_failure.status} counterfactual=${counterfactualReport?.verdict}`,
  );
}

/* ---------- Rust verdict over the real facts + artifact ---------- */
const rustReport = rustEvaluate(factsByLevel, "main");
evidence.rust_report = rustReport
  ? {
      verdict: rustReport.verdict,
      counts: rustReport.counts,
      aspect_verdicts: rustReport.aspect_verdicts,
      levels: rustReport.levels.map((l) => ({
        level_id: l.level_id,
        verdict: l.verdict,
      })),
    }
  : null;
if (!rustReport) {
  hardFail("rust-report", "el evaluador Rust no produjo informe");
}
evidence.duration_ms = Date.now() - startedMs;
if (hardFailuresOr(rustReport)) {
  evidence.verdict = "fail";
} else if (
  !rustReport ||
  rustReport.verdict === "partial" ||
  evidence.gui_edit?.status === "not_run"
) {
  evidence.verdict = "partial";
} else if (
  rustReport.verdict === "pass" &&
  evidence.gui_edit?.status === "pass" &&
  evidence.agent_edit?.status === "pass" &&
  evidence.restore?.status === "pass" &&
  evidence.deliberate_failure?.status === "pass"
) {
  evidence.verdict = "pass";
} else {
  evidence.verdict = "partial";
}
function hardFailuresOr(report) {
  return evidence.hard_failures.length > 0 || report?.verdict === "fail";
}
mkdirSync(dirname(OUT), { recursive: true });
writeFileSync(OUT, JSON.stringify(evidence, null, 2) + "\n");
console.log(`\nvalidar-792 TABLA por nivel (victoria; aspectos no-pass)`);
for (const id of levelIds) {
  const L = evidence.levels[id];
  const nonPass = Object.entries(L.facts)
    .filter(([, f]) => f.status !== "pass")
    .map(([a, f]) => `${a}=${f.status}`)
    .join(" ");
  console.log(
    `${id} win=${L.win.victory_observed} result=${L.win.result} scene=${short(L.scene_sha256)} snap=${short(L.load_snapshot_sha256)} no-pass: ${nonPass || "none"}`,
  );
}
console.log(
  `validar-792 rust_verdict=${rustReport?.verdict ?? "none"} counts=${JSON.stringify(rustReport?.counts ?? null)} verdict=${evidence.verdict} hard_failures=${evidence.hard_failures.length} duration_ms=${evidence.duration_ms} evidence=${OUT}`,
);
for (const hf of evidence.hard_failures)
  console.log(`validar-792 HARD_FAILURE ${hf.where}: ${hf.detail}`);
console.log(
  `validar-792 work=${WORK}${OWN_WORK && !has("--keep") ? " (borrado al salir)" : " (conservado)"}`,
);
process.exit(evidence.verdict === "pass" ? 0 : 1);
