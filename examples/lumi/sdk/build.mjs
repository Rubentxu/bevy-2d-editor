#!/usr/bin/env node
/**
 * TASK-558 [LUMI-04] — "El despertar" built from an EMPTY project
 * through the public SDK only (persistent transport =
 * `editor-sdk-server`, TASK-194/527), then verified headless through
 * the same public runtime surface. No hand-edited JSON, no copied
 * finished scene, no internal seeding: every project file below is
 * written by a public SDK/CLI operation.
 *
 * Level spec (same objective as the TASK-557 GUI route; roles are
 * the correspondence key between independent projects):
 *
 *   role            id              Name      pos        extra
 *   player (Lumi)   lumi            Player    (-320, 0)  PlayerController 200/400, atlas clip reposo
 *   ground          suelo           Ground    (0,-40)    scale 800x40
 *   platform x3     plataforma_1..3 PlatformA/B/C (-180,80) (0,120) (180,80), scale 160x24
 *   seeds x3        semilla_1..3    Pickup    (-160,0) (-40,40) (120,40)
 *   guardian        guardian        Enemy     (240, 0)   EnemyPatrol speed 60 range 120
 *   door            puerta          Goal      (320, 40)
 *
 * The `Name` values Pickup/Enemy/Goal are NOT cosmetic: the shared
 * gameplay runtime seeds its Pickup/EnemyDirection/Goal markers by
 * exact entity name (discovered here through the public runtime —
 * see README "huecos" H1). Entity ids stay distinct Spanish roles.
 *
 * Usage (from the repo root; binaries built with bld rust):
 *   bld rust cargo build -p editor-bevy \
 *     --bin editor-scene-cli --bin editor-sdk-server --bin play-scene
 *   node examples/lumi/sdk/build.mjs [--project-dir DIR]
 *        [--con-huecos] [--limpiar-propio] [--server PATH]
 *
 * --con-huecos adds disposable probe scenes/assets (distinct-name
 * markers, tile-layer paint, unregistered-schema field) meant for
 * throwaway temp projects ONLY (there is no public delete op for
 * scenes/assets, so probes would pollute a kept project).
 * LUMI_SDK_PREFIX=<dir> loads the packaged @bevy2d/editor-sdk from
 * that install (TASK-527) instead of the repo dist build.
 * Overrides: EDITOR_SDK_SERVER=<path>.
 *
 * Exit 0 = construction + runtime probes + invalid-value probes
 * all passed. Every operation is logged as one
 * `TASK558[op] {...}` JSON line with its duration in ms.
 */
import { createHash } from "node:crypto";
import {
  existsSync,
  mkdirSync,
  readFileSync,
  readdirSync,
  rmSync,
} from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const here = dirname(fileURLToPath(import.meta.url));
const repoRoot = resolve(here, "../../..");
const args = process.argv.slice(2);
const opt = (name, dflt) => {
  const i = args.indexOf(name);
  return i >= 0 && args[i + 1] ? args[i + 1] : dflt;
};
const has = (name) => args.includes(name);
const projectDir = resolve(opt("--project-dir", join(here, "project")));
const conHuecos = has("--con-huecos");
const limpiarPropio = has("--limpiar-propio");
const scenePath = "scenes/el-despertar.scene.json";
const lumiPngSrc = join(repoRoot, "examples/lumi/arte/lumi.png");

const sdkPrefix = process.env.LUMI_SDK_PREFIX
  ? resolve(process.env.LUMI_SDK_PREFIX)
  : join(repoRoot, "frontend/src/sdk/dist");
// Packaged installs expose dist/*.js under the package root; the
// repo dist build is itself the dist directory.
const sdkEntry = (file) =>
  [join(sdkPrefix, "dist", file), join(sdkPrefix, file)].find(existsSync)
  ?? join(sdkPrefix, "dist", file);
const { EditorSdk, component, vec2, animationClip } = await import(
  sdkEntry("index.js")
);
const { createNodePersistentTransport } = await import(
  sdkEntry("persistent-transport.js")
);

const sha256 = (bytes) =>
  createHash("sha256").update(bytes).digest("hex");
const log = (name, data) =>
  console.log(`TASK558[${name}] ` + JSON.stringify(data));
function fail(message) {
  log("FAIL", { message });
  process.exit(1);
}
function check(cond, label) {
  if (!cond) fail(`ASSERT FAILED: ${label}`);
  log("PASS", { label });
}
const ops = [];
async function op(name, fn) {
  const t0 = performance.now();
  try {
    const r = await fn();
    const ms = Math.round(performance.now() - t0);
    ops.push({ op: name, ms, ok: true });
    log(name, { ms, ok: true, result: r });
    return r;
  } catch (e) {
    const ms = Math.round(performance.now() - t0);
    const info = e?.info ?? { message: String(e?.message ?? e) };
    ops.push({ op: name, ms, ok: false, kind: info.kind });
    log(name, { ms, ok: false, error: info });
    throw e;
  }
}
async function opExpectFail(name, fn) {
  const t0 = performance.now();
  try {
    const r = await fn();
    const ms = Math.round(performance.now() - t0);
    ops.push({ op: name, ms, ok: false, kind: "unexpected-success" });
    log(name, { ms, ok: false, unexpected: r });
    return r;
  } catch (e) {
    const ms = Math.round(performance.now() - t0);
    const info = e?.info ?? { message: String(e?.message ?? e) };
    ops.push({ op: name, ms, ok: false, kind: info.kind });
    log(name, { ms, ok: false, error: info });
    return info;
  }
}
function locateServer() {
  if (process.env.EDITOR_SDK_SERVER)
    return resolve(process.env.EDITOR_SDK_SERVER);
  const explicit = opt("--server", null);
  if (explicit) return resolve(explicit);
  for (const profile of ["debug", "release"]) {
    const c = join(repoRoot, "target", profile, "editor-sdk-server");
    if (existsSync(c)) return c;
  }
  fail("editor-sdk-server not found; build with bld rust cargo build "
    + "-p editor-bevy --bin editor-sdk-server or set EDITOR_SDK_SERVER");
}

// Only paths this builder owns may be removed on --limpiar-propio;
// anything else in the target dir is the user's and stops the run.
const OWNED = [
  "scenes/el-despertar.scene.json",
  "scenes/sonda-huecos.scene.json",
  "assets",
  "resources",
  "logic_graphs",
  "project.json",
  ".editor-write.lock",
];
function cleanOwned() {
  if (!existsSync(projectDir)) return;
  const allowedTop = new Set([
    "scenes", "assets", "resources", "logic_graphs",
    "project.json", ".editor-write.lock",
  ]);
  const foreign = readdirSync(projectDir).filter((n) => !allowedTop.has(n));
  if (foreign.length > 0) {
    fail(`project dir holds foreign entries, refusing: ${foreign.join(", ")}`);
  }
  for (const rel of OWNED) {
    rmSync(join(projectDir, rel), { recursive: true, force: true });
  }
  log("clean-owned", { removed: OWNED });
}

const WHITE = { r: 1, g: 1, b: 1, a: 1 };
function baseComponents(name, x, y, { sx = 1, sy = 1, anchor = "Center" } = {}) {
  return [
    component("editor.Name", { name }),
    component("editor.Transform2D", {
      translation: vec2(x, y),
      rotation: 0,
      scale: { x: sx, y: sy },
    }),
    component("editor.Sprite2D", { asset: "lumi.png", color: WHITE, anchor }),
    component("editor.Visible", { visible: true }),
  ];
}
// Atlas cell -> single-frame clip (lumi.png: 8 cols x 32px;
// order: reposo, paso, salto, semilla, enemigo, tierra, puerta, plataforma).
const cellClip = (name, cell) =>
  animationClip({
    name,
    atlas: "lumi.png",
    frames: [{ x: cell * 32, y: 0, w: 32, h: 32 }],
    frameDurationMs: 120,
    loop: true,
  });
const CLIPS = [
  cellClip("reposo", 0),
  cellClip("semilla", 3),
  cellClip("enemigo", 4),
  cellClip("tierra", 5),
  cellClip("puerta", 6),
  cellClip("plataforma", 7),
];

const wall0 = performance.now();
let transport;
try {
  if (existsSync(projectDir) && readdirSync(projectDir).length > 0) {
    if (!limpiarPropio) {
      fail("project dir is not empty; pass --limpiar-propio to rebuild "
        + "the paths this builder owns, or use a fresh --project-dir");
    }
    cleanOwned();
  }
  mkdirSync(projectDir, { recursive: true });
  const serverPath = locateServer();
  transport = createNodePersistentTransport({
    serverPath, projectDir, timeoutMs: 120_000,
  });
  const sdk = new EditorSdk({ projectDir, transport });
  log("setup", { projectDir, serverPath, sdkPrefix, conHuecos });

  // ── Discovery through the public surface (empty project) ─────────
  await op("sdk.validateCompatibility", () => sdk.validateCompatibility());
  const inventory = await op("sdk.capabilities", () => sdk.capabilities());
  const caps = inventory.capabilities ?? [];
  const relevant = caps.filter((c) =>
    /scene\.|entity|component|asset\.import|anim|runtime|generator|gallery|paint|tile|logic/.test(c.id),
  );
  log("discovery.inventory", {
    version: inventory.version,
    total: caps.length,
    available: caps.filter((c) => c.status === "available").length,
    relevant: relevant.map((c) => `${c.id}:${c.status}`),
  });
  const schemas = await op("sdk.listComponentSchemas", () =>
    sdk.listComponentSchemas(),
  );
  log("discovery.schemas", {
    count: schemas.count,
    typeIds: (schemas.schemas ?? []).map((s) => s.type_id),
    hasGamePlayerController: (schemas.schemas ?? []).some(
      (s) => s.type_id === "game.PlayerController",
    ),
  });
  const nodeTypes = await op("sdk.listLogicNodeTypes", () =>
    sdk.listLogicNodeTypes(),
  );
  log("discovery.logic-node-types", {
    count: nodeTypes.count,
    ids: (nodeTypes.node_types ?? []).map((n) => n.node_type_id),
  });
  const gens = await op("sdk.listGenerators", () => sdk.listGenerators());
  log("discovery.generators", { count: gens.count });
  await opExpectFail("sdk.describeGenerator(gen.platformer.fragment)", () =>
    sdk.describeGenerator("gen.platformer.fragment"),
  );

  // ── Art through the public import route (TASK-556 resource) ──────
  const imported = await op("sdk.importAssetFile(lumi.png)", () =>
    sdk.importAssetFile({
      fromPath: lumiPngSrc, name: "lumi.png", mimeType: "image/png",
    }),
  );
  check(imported.ok && imported.id === "lumi.png", "lumi.png imported as lumi.png");
  const storedPng = readFileSync(join(projectDir, "resources/lumi.png"));
  check(
    sha256(storedPng) === sha256(readFileSync(lumiPngSrc)),
    "stored lumi.png bytes match examples/lumi/arte/lumi.png",
  );

  // ── Scene + entities, one public op per entity ───────────────────
  await op("sdk.createScene", () =>
    sdk.createScene({
      path: scenePath, sceneId: "el-despertar", name: "El despertar",
    }),
  );
  const E = (id, name, x, y, extra = [], opts = {}) =>
    op(`sdk.createEntity(${id})`, () =>
      sdk.createEntity({
        path: scenePath, id, name,
        components: [...baseComponents(name, x, y, opts), ...extra],
      }),
    );
  // jump_force starts at 300 on purpose: corrected to 400 below via
  // the dedicated set-field op, so that op is load-bearing, not theatre.
  await E("lumi", "Player", -320, 0, [
    component("game.PlayerController", { speed: 200, jump_force: 300 }),
  ]);
  await E("suelo", "Ground", 0, -40, [], { sx: 800, sy: 40, anchor: "BottomCenter" });
  await E("plataforma_1", "PlatformA", -180, 80, [], { sx: 160, sy: 24 });
  await E("plataforma_2", "PlatformB", 0, 120, [], { sx: 160, sy: 24 });
  await E("plataforma_3", "PlatformC", 180, 80, [], { sx: 160, sy: 24 });
  await E("semilla_1", "Pickup", -160, 0);
  await E("semilla_2", "Pickup", -40, 40);
  await E("semilla_3", "Pickup", 120, 40);
  await E("guardian", "Enemy", 240, 0, [
    component("game.EnemyPatrol", { speed: 60, patrol_range: 120 }),
  ]);
  await E("puerta", "Goal", 320, 40);

  await op("sdk.setComponentField(lumi.jump_force=400)", () =>
    sdk.setComponentField({
      path: scenePath, entityId: "lumi",
      typeId: "game.PlayerController", fieldPath: "jump_force", value: 400,
    }),
  );
  const lumi = await op("sdk.getEntity(lumi)", () =>
    sdk.getEntity(scenePath, "lumi"),
  );
  const pc = (lumi.entity.components ?? []).find(
    (c) => c.type_id === "game.PlayerController",
  );
  check(pc?.values?.jump_force === 400, "lumi jump_force corrected to 400");

  for (const clip of CLIPS) {
    await op(`sdk.upsertAnimationClip(${clip.name})`, () =>
      sdk.upsertAnimationClip({ path: scenePath, clip }),
    );
  }
  const assigns = [
    ["lumi", "reposo"], ["suelo", "tierra"],
    ["plataforma_1", "plataforma"], ["plataforma_2", "plataforma"],
    ["plataforma_3", "plataforma"],
    ["semilla_1", "semilla"], ["semilla_2", "semilla"], ["semilla_3", "semilla"],
    ["guardian", "enemigo"], ["puerta", "puerta"],
  ];
  for (const [entityId, clipName] of assigns) {
    await op(`sdk.assignAnimationClip(${entityId}=${clipName})`, () =>
      sdk.assignAnimationClip({ path: scenePath, entityId, clipName }),
    );
  }

  const sceneFile = join(projectDir, scenePath);
  const stateOf = async () => ({
    revision: (await sdk.getScene(scenePath)).revision,
    sha256: sha256(readFileSync(sceneFile)),
  });

  // ── Invalid values ───────────────────────────────────────────────
  // Probe 1 (hueco H4): a wrong-typed field. The service accepts it
  // (observed on editor.Transform2D.translation.x AND on
  // game.PlayerController.speed: the string is persisted over the
  // number). The builder restores the correct value through the
  // same public op and verifies it; probes 2-3 prove the atomic
  // no-partial-change path. (Restoring a NEGATIVE number through
  // this op fails at argv parsing — hueco H5, probed in --con-huecos
  // — so this probe uses the positive `speed` field.)
  {
    const attempt = await opExpectFail(
      "sdk.setComponentField(speed='abc')",
      () =>
        sdk.setComponentField({
          path: scenePath, entityId: "lumi",
          typeId: "game.PlayerController", fieldPath: "speed", value: "abc",
        }),
    );
    const readSpeed = async () =>
      ((await sdk.getEntity(scenePath, "lumi")).entity.components ?? []).find(
        (c) => c.type_id === "game.PlayerController",
      )?.values?.speed;
    const storedSpeed = await readSpeed();
    if (attempt.kind === undefined) {
      log("hueco.wrong-typed-field-accepted", {
        storedSpeed,
        conclusion:
          "component-set-field performs no field-type validation: "
          + "the string was persisted over the number (200 -> 'abc')",
      });
      await op("sdk.setComponentField(restore speed=200)", () =>
        sdk.setComponentField({
          path: scenePath, entityId: "lumi",
          typeId: "game.PlayerController", fieldPath: "speed", value: 200,
        }),
      );
    }
    const restoredSpeed = await readSpeed();
    log("invalid-probe.wrong-typed-field", { storedSpeed, restoredSpeed });
    check(restoredSpeed === 200, "lumi speed restored to 200");
  }
  // Probe 3: stale expectedRevision on save -> revision_conflict,
  // stored scene byte-identical.
  {
    const before = await stateOf();
    const doc = (await sdk.openScene(scenePath)).scene;
    await opExpectFail("sdk.saveScene(stale expectedRevision)", () =>
      sdk.saveScene({
        path: scenePath, document: doc, expectedRevision: "0".repeat(64),
      }),
    );
    const after = await stateOf();
    log("invalid-probe.stale-revision", { before, after });
    check(
      after.revision === before.revision && after.sha256 === before.sha256,
      "stale-revision save left revision and file bytes unchanged",
    );
  }
  {
    const before = await stateOf();
    await opExpectFail("sdk.createEntity(duplicate id=lumi)", () =>
      sdk.createEntity({
        path: scenePath, id: "lumi", name: "Player",
        components: baseComponents("Player", 0, 0),
      }),
    );
    const after = await stateOf();
    log("invalid-probe.duplicate-id", { before, after });
    check(
      after.revision === before.revision && after.sha256 === before.sha256,
      "duplicate entity id left revision and file bytes unchanged",
    );
  }

  // ── Runtime rules through the public persistent surface ──────────
  // Tick math (observed): dt=0.1s, speed 200 -> 20 u/tick,
  // jump_force 400 -> +40 on the rising edge, patrol 60 -> 6 u/tick.
  const R = { right: true };
  const RJ = { right: true, jump: true };
  const seq = (input, n) => Array.from({ length: n }, () => input);
  const snapFields = (s) => ({
    tick_count: s.tick_count,
    score: s.score,
    total_pickups: s.total_pickups,
    match_outcome: s.match_outcome,
    outcome_tick: s.outcome_tick,
    player: s.entities.find((e) => e.name === "Player")?.translation,
    enemy: s.entities.find((e) => e.name === "Enemy")?.translation,
    entities_named: s.entities.map((e) => e.name),
  });
  async function drive(label, tokens) {
    const launched = await op(`runtime.launch(${label})`, () =>
      sdk.launchRuntime(scenePath),
    );
    const sid = launched.session_id;
    let snap = launched.snapshot;
    let goalOverlapScore = null;
    for (const input of tokens) {
      snap = (await sdk.stepRuntime(sid, { ticks: 1, input })).snapshot;
      const px = snap.entities.find((e) => e.name === "Player")?.translation?.[0];
      const py = snap.entities.find((e) => e.name === "Player")?.translation?.[1];
      if (px !== undefined && Math.abs(px - 320) < 32 && Math.abs(py - 40) < 32) {
        goalOverlapScore = snap.score;
      }
      if (snap.match_outcome !== "playing") break;
    }
    log(`runtime.${label}`, { ...snapFields(snap), goalOverlapScore });
    return { sid, snap, goalOverlapScore };
  }

  // WIN: ground seed, jump (y=40 lane), two airborne seeds, door.
  const win = await drive(
    "win",
    [...seq(R, 12), RJ, ...seq(R, 25)],
  );
  check(win.snap.match_outcome === "win", "win path ends in win");
  check(win.snap.score === 3 && win.snap.total_pickups === 3, "win path score 3/3");
  check(
    win.snap.entities.find((e) => e.name === "Player")?.translation?.[1] === 40,
    "win path player travelled the jumped lane (y=40)",
  );

  // No restart input exists on this surface: {restart:true} is
  // silently ignored (tick advances, match state untouched).
  {
    const beforeTick = win.snap.tick_count;
    const after = (
      await op("runtime.step({restart:true}) [hueco probe]", () =>
        sdk.stepRuntime(win.sid, { ticks: 1, input: { restart: true } }),
      )
    ).snapshot;
    log("hueco.restart-input", {
      beforeTick, afterTick: after.tick_count,
      score: after.score, outcome: after.match_outcome,
      conclusion: after.tick_count === beforeTick + 1 && after.score === 3
        ? "restart input ignored: no SDK restart"
        : "UNEXPECTED",
    });
    check(
      after.tick_count === beforeTick + 1 && after.score === 3,
      "restart:true does not restart (documented hueco)",
    );
    await op("runtime.close(win)", () => sdk.closeRuntime(win.sid));
  }

  // INCOMPLETE: door reached with only 1/3 seeds -> still playing.
  const incomplete = await drive(
    "incomplete",
    [...seq(R, 25), RJ, ...seq(R, 8)],
  );
  check(incomplete.snap.match_outcome === "playing", "incomplete path still playing at door");
  check(incomplete.snap.score === 1 && incomplete.snap.total_pickups === 3, "incomplete path score 1/3");
  check(incomplete.goalOverlapScore === 1, "door overlap with 1/3 did not win");
  await op("runtime.close(incomplete)", () =>
    sdk.closeRuntime(incomplete.sid),
  );

  // LOSE: ground lane into the guardian patrol.
  const lose = await drive("lose-enemy", seq(R, 60));
  check(lose.snap.match_outcome === "lose_enemy", "ground lane into guardian loses");
  await op("runtime.close(lose)", () => sdk.closeRuntime(lose.sid));

  // RESTART (SDK route): relaunch the same stored scene fresh.
  const relaunched = await op("runtime.launch(after-lose relaunch)", () =>
    sdk.launchRuntime(scenePath),
  );
  const fresh = relaunched.snapshot;
  log("runtime.relaunch", snapFields(fresh));
  check(
    fresh.tick_count === 0 && fresh.score === 0
      && fresh.total_pickups === 3 && fresh.match_outcome === "playing",
    "relaunch restores score 0/3, tick 0, playing",
  );
  check(
    fresh.entities.find((e) => e.name === "Player")?.translation?.[0] === -320,
    "relaunch respawns lumi at (-320,0)",
  );
  check(
    fresh.entities.filter((e) => e.name === "Pickup").length === 1,
    "snapshot collapses 3 homonymous Pickup names to 1 entry (known D6 residuo)",
  );
  await op("runtime.close(relaunch)", () =>
    sdk.closeRuntime(relaunched.session_id),
  );

  // ── Hueco probes (disposable projects only; see header) ───────────
  if (conHuecos) {
    log("huecos.begin", { mode: "disposable-only" });
    const sondaPath = "scenes/sonda-huecos.scene.json";
    await op("hueco.createScene(sonda)", () =>
      sdk.createScene({ path: sondaPath, sceneId: "sonda", name: "Sonda" }),
    );
    const S = (id, name, x, y, extra = []) =>
      op(`hueco.createEntity(${id}:${name})`, () =>
        sdk.createEntity({
          path: sondaPath, id, name,
          components: [...baseComponents(name, x, y), ...extra],
        }),
      );
    await S("semilla_a", "Semilla", 40, 0);
    await S("guardian_a", "Guardian", 200, 0, [
      component("game.EnemyPatrol", { speed: 60, patrol_range: 120 }),
    ]);
    await S("puerta_a", "Puerta", 400, 0);
    await S("player", "Player", 0, 0, [
      component("game.PlayerController", { speed: 200, jump_force: 400 }),
    ]);
    const sonda = await op("hueco.runtime.launch(sonda)", () =>
      sdk.launchRuntime(sondaPath),
    );
    const sSnap = (
      await sdk.stepRuntime(sonda.session_id, { ticks: 10, input: {} })
    ).snapshot;
    log("hueco.distinct-names-verdict", {
      total_pickups: sSnap.total_pickups,
      guardian: sSnap.entities.find((e) => e.name === "Guardian"),
      conclusion:
        "Semilla/Guardian/Puerta names are inert: no Pickup marker, "
        + "no patrol. Runtime roles require exact names "
        + "Pickup/Enemy/Goal (H1).",
    });
    check(sSnap.total_pickups === 0, "distinct names do not count as pickups");
    await op("hueco.runtime.close(sonda)", () =>
      sdk.closeRuntime(sonda.session_id),
    );
    // Unregistered-schema component: does a wrong-typed field stick?
    const r = await opExpectFail(
      "hueco.setComponentField(speed='rapido')",
      () =>
        sdk.setComponentField({
          path: sondaPath, entityId: "player",
          typeId: "game.PlayerController", fieldPath: "speed", value: "rapido",
        }),
    );
    const stored = await sdk.getEntity(sondaPath, "player");
    const storedSpeed = (stored.entity.components ?? []).find(
      (c) => c.type_id === "game.PlayerController",
    )?.values?.speed;
    log("hueco.unregistered-schema-verdict", {
      rejected: r !== undefined && r.kind !== undefined,
      storedSpeed,
    });
    // Negative scalar through set-field: argv parsing (H5).
    await opExpectFail("hueco.setComponentField(translation.x=-5)", () =>
      sdk.setComponentField({
        path: sondaPath, entityId: "player",
        typeId: "editor.Transform2D", fieldPath: "translation.x", value: -5,
      }),
    );
    // Tile layer: no public layer-create op exists.
    await op("hueco.asset-create(levels/sonda-tiles)", () =>
      sdk.createSceneAsset({ logicalPath: "levels/sonda-tiles", role: "level" }),
    );
    await opExpectFail("hueco.asset-paint-tile(no layer-create op)", () =>
      sdk.paintTile({
        logicalPath: "levels/sonda-tiles", layerId: "ground",
        x: 0, y: 0, tilesetId: "lumi/tiles", localIndex: 1,
      }),
    );
    log("huecos.end", {});
  }

  // ── Close the SDK server; CLI verification is a separate step ────
  const finalScene = await op("sdk.getScene(final)", () =>
    sdk.getScene(scenePath),
  );
  const reopened = await op("sdk.openScene(final)", () =>
    sdk.openScene(scenePath),
  );
  const finalSha = sha256(readFileSync(sceneFile));
  log("built", {
    path: scenePath,
    revision: finalScene.revision,
    entity_count: finalScene.entity_count,
    scene_sha256: finalSha,
    reopened_entity_ids: (reopened.scene?.entities ?? []).map((e) => e.id),
  });
  await op("sdk.close (server shutdown)", () => sdk.close());
  transport = null;
  log("server-closed", { note: "persistent server disposed; CLI reads next" });
  log("SUMMARY", {
    projectDir,
    scene_sha256: finalSha,
    revision: finalScene.revision,
    totalMs: Math.round(performance.now() - wall0),
    ops: ops.length,
    failedOps: ops.filter((o) => !o.ok).map((o) => `${o.op}:${o.kind}`),
    opMsTotal: ops.reduce((a, o) => a + o.ms, 0),
    conHuecos,
  });
  console.log("TASK558 BUILD PASS");
} catch (e) {
  console.error(e instanceof Error ? (e.stack ?? e.message) : String(e));
  process.exitCode = 1;
} finally {
  await transport?.dispose?.().catch(() => undefined);
}


