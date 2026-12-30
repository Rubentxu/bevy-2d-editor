/**
 * Headless node proof for the Build/Export handoff service
 * (TASK-586, PG-09 R16). Bundled and run by the shared TASK-403
 * Node runner (`node tools/pipeline-inventory/node-proofs.mjs`),
 * same harness as `play-window-handoff.test.ts`. The Playwright
 * spec (`tests/task586-build-export.spec.ts`) covers the GUI →
 * download → native build/export round-trip; this layer pins
 * the pure contract:
 *
 * - ordered scenes (project.json scenes[] first, then by path)
 *   with icon, name, short version and size estimate
 * - start-scene resolution is always recorded, never silent
 * - destination / storage-space / build-id validation
 * - a source that changes mid-build flags changedDuringBuild;
 *   a cancelled build downloads nothing (throws cancelled)
 * - commands carry the package SHA-256 and the exact native
 *   build/export invocations; two builds are byte-identical
 */

import {
  buildBuildExportPackage,
  buildExportCommand,
  buildExportPendingHostRequest,
  BuildExportCancelledError,
  planBuildExport,
  validateBuildDestination,
  validateBuildId,
  validateStorageSpace,
  type BuildExportSource,
} from "./build-export-handoff";
import { readBackupZip, sha256Hex } from "./project-backup";
import {
  resolveSceneToken,
  sceneFileStem,
  type SceneResolutionCandidate,
} from "./scene-resolver";

let assertions = 0;

function check(condition: boolean, label: string): void {
  assertions += 1;
  if (!condition) throw new Error(`assertion failed: ${label}`);
  console.log(`ok ${assertions} - ${label}`);
}

function eq(actual: unknown, expected: unknown, label: string): void {
  assertions += 1;
  const a = JSON.stringify(actual);
  const e = JSON.stringify(expected);
  if (a !== e) {
    throw new Error(`assertion failed: ${label} (got ${a}, want ${e})`);
  }
  console.log(`ok ${assertions} - ${label}`);
}

async function rejects(
  run: () => Promise<unknown>,
  label: string,
  messagePart: string,
): Promise<void> {
  assertions += 1;
  try {
    await run();
  } catch (e) {
    const message = e instanceof Error ? e.message : String(e);
    if (!message.includes(messagePart)) {
      throw new Error(
        `assertion failed: ${label} (error "${message}" lacks "${messagePart}")`,
      );
    }
    console.log(`ok ${assertions} - ${label}`);
    return;
  }
  throw new Error(`assertion failed: ${label} (resolved instead of rejecting)`);
}

const enc = new TextEncoder();
const dec = new TextDecoder();

function sceneJson(sceneId: string, name: string, marker: string): string {
  return JSON.stringify({
    version: "0.1",
    scene_id: sceneId,
    name,
    entities: [{ id: marker, components: [] }],
  });
}

function fakeSource(files: ReadonlyMap<string, Uint8Array>): BuildExportSource {
  return {
    listTree: async () => [...files.keys()],
    loadBinary: async (path) => {
      const hit = files.get(path);
      if (!hit) throw new Error(`fake source: no such file ${path}`);
      return hit;
    },
  };
}

function baseFiles(): Map<string, Uint8Array> {
  return new Map<string, Uint8Array>([
    [
      "project.json",
      enc.encode(
        JSON.stringify({
          version: "2.3",
          name: "handoff586",
          scenes: ["Beta", "Alpha"],
          active_scene: "Beta",
        }),
      ),
    ],
    ["icon.png", new Uint8Array([137, 80, 78, 71])],
    [
      "scenes/Alpha.scene.json",
      enc.encode(sceneJson("id-alpha", "Alpha", "a1")),
    ],
    ["scenes/Beta.scene.json", enc.encode(sceneJson("id-beta", "Beta", "b1"))],
    [
      "scenes/Gamma.scene.json",
      enc.encode(sceneJson("id-gamma", "Gamma", "g1")),
    ],
    ["resources/hero.bin", new Uint8Array([0, 1, 2, 250])],
    ["scenes/Alpha.scene.json.tmp", enc.encode("incomplete shadow")],
    ["dock-prefs.json", enc.encode('{"schemaVersion":4}')],
  ]);
}

async function proofPlan(): Promise<void> {
  const files = baseFiles();
  const plan = await planBuildExport(fakeSource(files));
  eq(plan.projectName, "handoff586", "plan: project name from project.json");
  eq(plan.projectVersion, "2.3", "plan: project version from project.json");
  eq(plan.iconPath, "icon.png", "plan: root icon detected");
  eq(
    plan.scenes.map((s) => s.name),
    ["Beta", "Alpha", "Gamma"],
    "plan: scenes ordered by project.json scenes[] then path",
  );
  eq(
    plan.startScenePath,
    "scenes/Beta.scene.json",
    "plan: active_scene resolves",
  );
  check(
    (plan.startResolution ?? "").includes("active_scene"),
    "plan: start resolution recorded",
  );
  const beta = plan.scenes[0];
  eq(
    beta.shortVersion,
    beta.sha256.slice(0, 8),
    "plan: short version is sha prefix",
  );
  eq(
    beta.bytes,
    files.get("scenes/Beta.scene.json")!.length,
    "plan: scene bytes",
  );
  check(beta.isStart, "plan: start row flagged");
  const expectedEstimate = [...files.entries()]
    .filter(([p]) => !p.endsWith(".tmp") && p !== "dock-prefs.json")
    .reduce((sum, [, b]) => sum + b.length, 0);
  eq(
    plan.estimateBytes,
    expectedEstimate,
    "plan: estimate sums collected files only",
  );
  check(plan.fingerprint.length === 64, "plan: fingerprint is sha256 hex");
  check(
    plan.topLevelEntries.includes("scenes"),
    "plan: top-level entries recorded for destination guard",
  );
}

async function proofMissingListedScene(): Promise<void> {
  const files = baseFiles();
  files.set(
    "project.json",
    enc.encode(
      JSON.stringify({
        version: "0.1",
        name: "broken586",
        scenes: ["Alpha", "Ghost"],
      }),
    ),
  );
  const plan = await planBuildExport(fakeSource(files));
  const diag = plan.diagnostics.find((d) => d.code === "missing_listed_scene");
  check(diag !== undefined, "missing listed scene: diagnostic raised");
  eq(
    diag!.originPath,
    "project.json",
    "missing listed scene: origin is project.json",
  );
  eq(
    diag!.originRef,
    "scenes[1]",
    "missing listed scene: origin ref scenes[1]",
  );
  check(diag!.blocking, "missing listed scene: blocking");
  await rejects(
    () =>
      buildBuildExportPackage(fakeSource(files), {
        mode: "build",
        profile: "desktop",
        target: "linux",
        destination: "dist/games/broken586",
      }),
    "missing listed scene: package build refuses",
    "Cannot build yet",
  );
}

function proofValidation(): void {
  eq(
    validateBuildDestination("dist/games/x", ["scenes", "project.json"]),
    null,
    "destination: fresh relative path accepted",
  );
  eq(
    validateBuildDestination("scenes", ["scenes"])?.code,
    "destination_exists",
    "destination: existing top-level entry refused",
  );
  eq(
    validateBuildDestination("", ["scenes"])?.code,
    "destination_empty",
    "destination: empty refused",
  );
  eq(
    validateBuildDestination("/tmp/x", [])?.code,
    "destination_absolute",
    "destination: absolute refused",
  );
  eq(
    validateStorageSpace(10_000, 5_000, 0)?.code,
    "insufficient_space",
    "space: estimate above free quota refused",
  );
  eq(validateStorageSpace(100, 5_000, 0), null, "space: fits accepted");
  eq(
    validateStorageSpace(100, null, null),
    null,
    "space: unknown quota does not block",
  );
  eq(validateBuildId("a".repeat(64)), null, "build id: 64-hex accepted");
  eq(
    validateBuildId("fingerprint-test-586"),
    null,
    "build id: fingerprint token accepted",
  );
  eq(validateBuildId("")?.code, "build_id_empty", "build id: empty refused");
  eq(
    validateBuildId("a b")?.code,
    "build_id_invalid",
    "build id: spaces refused",
  );
}

async function proofPackage(): Promise<void> {
  const files = baseFiles();
  const pkg = await buildBuildExportPackage(fakeSource(files), {
    mode: "build",
    profile: "desktop",
    target: "linux",
    destination: "dist/games/handoff586",
    startScenePath: "scenes/Alpha.scene.json",
  });
  eq(
    pkg.manifest.format,
    "bevy2d-build-export-handoff",
    "package: manifest format",
  );
  eq(
    pkg.startScenePath,
    "scenes/Alpha.scene.json",
    "package: chosen start scene wins",
  );
  eq(pkg.changedDuringBuild, false, "package: stable source unchanged");
  eq(
    pkg.changedSinceOpened,
    false,
    "package: no opened fingerprint, no change claim",
  );
  check(
    pkg.commands.build.includes(
      "./scripts/build-game.sh build --project-dir bevy2d-build-files --out 'dist/games/handoff586'",
    ),
    "package: build command exact",
  );
  check(
    pkg.commands.buildRun.includes(
      `--start-scene 'scenes/Alpha.scene.json' --expected-revision '${pkg.plan.fingerprint}' --run`,
    ),
    "package: build&run command carries --run after the revision pin",
  );
  // TASK-791 AC2/AC3: both native spellings pin the packed
  // revision, so a stale extracted folder is refused by the
  // host build instead of being assembled silently.
  check(
    pkg.commands.build.includes(
      `--expected-revision '${pkg.plan.fingerprint}'`,
    ),
    "791 package: build command pins the packed revision (plan fingerprint)",
  );
  eq(
    pkg.manifest.fingerprintBefore,
    pkg.plan.fingerprint,
    "791 package: pinned revision is the manifest fingerprintBefore",
  );
  check(
    pkg.commands.build.includes(pkg.packageSha256),
    "package: build command carries package sha256",
  );
  eq(
    pkg.commands.openFolder,
    "xdg-open 'dist/games/handoff586'",
    "package: open-folder command",
  );
  const exportCmd = buildExportCommand({
    buildDir: "dist/games/handoff586",
    outTar: "dist/games/handoff586.tar.gz",
    buildId: "b".repeat(64),
  });
  check(
    exportCmd.includes(
      `./scripts/export-game.sh export --build-dir 'dist/games/handoff586' --out 'dist/games/handoff586.tar.gz' --id '${"b".repeat(64)}'`,
    ),
    "package: export command binds the immutable id",
  );

  const unzipped = await readBackupZip(pkg.zipBytes);
  const manifest = JSON.parse(
    dec.decode(unzipped.get("build-export-handoff.json")!),
  );
  eq(
    manifest.destination,
    "dist/games/handoff586",
    "package: manifest destination",
  );
  eq(manifest.iconPath, "icon.png", "package: manifest icon");
  eq(
    await sha256Hex(pkg.zipBytes),
    pkg.packageSha256,
    "package: sha256 matches zip bytes",
  );
  const again = await buildBuildExportPackage(fakeSource(files), {
    mode: "build",
    profile: "desktop",
    target: "linux",
    destination: "dist/games/handoff586",
    startScenePath: "scenes/Alpha.scene.json",
  });
  eq(
    await sha256Hex(again.zipBytes),
    pkg.packageSha256,
    "package: deterministic for the same revision",
  );
}

async function proofChangeAndCancel(): Promise<void> {
  const files = baseFiles();
  let mutated = false;
  const mutating = fakeSource(files);
  const pkg = await buildBuildExportPackage(mutating, {
    mode: "build",
    profile: "desktop",
    target: "linux",
    destination: "dist/games/handoff586",
    openedFingerprint: "0".repeat(64),
    onPhase: (phase) => {
      if (phase === "hash" && !mutated) {
        mutated = true;
        files.set(
          "scenes/Late.scene.json",
          enc.encode(sceneJson("id-late", "Late", "l1")),
        );
      }
    },
  });
  check(mutated, "change: source mutated mid-build");
  eq(pkg.changedDuringBuild, true, "change: mid-build edit flagged");
  eq(pkg.changedSinceOpened, true, "change: opened-vs-collected drift flagged");
  check(
    pkg.manifest.fingerprintBefore !== pkg.manifest.fingerprintAfter,
    "change: fingerprints recorded differ",
  );

  let cancelled = false;
  await rejects(
    () =>
      buildBuildExportPackage(fakeSource(baseFiles()), {
        mode: "build",
        profile: "desktop",
        target: "linux",
        destination: "dist/games/handoff586",
        isCancelled: () => cancelled,
        onPhase: (phase) => {
          if (phase === "order") cancelled = true;
        },
      }),
    "cancel: preparation aborts",
    "cancelled by the user",
  );
  check(
    new BuildExportCancelledError() instanceof BuildExportCancelledError,
    "cancel: typed error exported for the dialog",
  );
}

/**
 * TASK-641: the TS fingerprint IS the Rust `game.plan`
 * fingerprint — SHA-256 of the compact canonical JSON map of
 * playable inputs (all `.json` + referenced resources;
 * unreferenced non-JSON and transfer receipts stay out,
 * TASK-618). The expected value is recomputed here from the
 * fixture bytes by the Rust rule, not via the module under
 * test, so a divergent second algorithm fails this proof.
 */
async function proofFingerprintParity641(): Promise<void> {
  const scene = JSON.stringify({
    version: "0.1",
    scene_id: "main641",
    name: "Main",
    entities: [
      {
        id: "p641",
        components: [
          { type_id: "editor.Sprite2D", values: { asset: "hero.png" } },
        ],
      },
    ],
  });
  const project = JSON.stringify({
    version: "1.0",
    name: "parity641",
    scenes: ["Main"],
    active_scene: "Main",
  });
  const files = new Map<string, Uint8Array>([
    ["project.json", enc.encode(project)],
    ["scenes/Main.scene.json", enc.encode(scene)],
    ["resources/hero.png", new Uint8Array([137, 80, 78, 71, 641 % 256])],
    ["README.md", enc.encode("# parity641\n")],
    ["icon.png", new Uint8Array([137, 80, 78, 71])],
  ]);
  const rustExpected = async (
    current: ReadonlyMap<string, Uint8Array>,
  ): Promise<string> => {
    const inputs: Record<string, string> = {};
    for (const path of [
      "project.json",
      "resources/hero.png",
      "scenes/Main.scene.json",
    ]) {
      inputs[path] = await sha256Hex(current.get(path)!);
    }
    const sorted: Record<string, string> = {};
    for (const key of Object.keys(inputs).sort()) sorted[key] = inputs[key];
    return sha256Hex(enc.encode(JSON.stringify(sorted)));
  };

  const plan = await planBuildExport(fakeSource(files));
  eq(
    plan.fingerprint,
    await rustExpected(files),
    "641 parity: TS fingerprint equals the Rust canonical-JSON fingerprint",
  );

  // Referenced resource is a playable input: mutating it moves
  // both fingerprints (here: the Rust-rule recomputation).
  files.set("resources/hero.png", new Uint8Array([1, 2, 3, 4]));
  const afterResource = await planBuildExport(fakeSource(files));
  check(
    afterResource.fingerprint !== plan.fingerprint,
    "641 parity: referenced-resource edit invalidates the fingerprint",
  );
  eq(
    afterResource.fingerprint,
    await rustExpected(files),
    "641 parity: fingerprint after resource edit still equals the Rust rule",
  );

  // Unreferenced non-JSON is no input on either side.
  files.set("README.md", enc.encode("# changed\n"));
  const afterReadme = await planBuildExport(fakeSource(files));
  eq(
    afterReadme.fingerprint,
    afterResource.fingerprint,
    "641 parity: unreferenced README edit does not move the fingerprint",
  );

  // A stale transfer receipt in storage stays outside identity.
  files.set("build-export-handoff.json", enc.encode('{"stale":true}'));
  const afterReceipt = await planBuildExport(fakeSource(files));
  eq(
    afterReceipt.fingerprint,
    afterResource.fingerprint,
    "641 parity: stale transfer receipt stays outside the fingerprint (TASK-618)",
  );
}

/**
 * TASK-672 (R25-02): start-scene resolution must not depend on
 * candidate order. "shared" is A's name but B's scene_id, so the
 * documented category order (exact ID, then exact path, then
 * unique alias) must select B with the input in either order —
 * the old mixed `find` selected whichever candidate came first.
 */
function crossFiles(reversed: boolean): Map<string, Uint8Array> {
  const a: [string, Uint8Array] = [
    "scenes/A.scene.json",
    enc.encode(sceneJson("id-a", "shared", "a1")),
  ];
  const b: [string, Uint8Array] = [
    "scenes/B.scene.json",
    enc.encode(sceneJson("shared", "Bee", "b1")),
  ];
  const c: [string, Uint8Array] = [
    "scenes/C.scene.json",
    enc.encode(sceneJson("id-c", "Cee", "c1")),
  ];
  const project: [string, Uint8Array] = [
    "project.json",
    enc.encode(
      JSON.stringify({
        version: "0.1",
        name: "cross672",
        scenes: ["shared", "Cee"],
        active_scene: "shared",
      }),
    ),
  ];
  const scenes = reversed ? [b, a, c] : [a, b, c];
  return new Map<string, Uint8Array>([project, ...scenes]);
}

async function proofOrderIndependent672(): Promise<void> {
  for (const reversed of [false, true]) {
    const tag = reversed ? "B/A" : "A/B";
    const plan = await planBuildExport(fakeSource(crossFiles(reversed)));
    eq(
      plan.startScenePath,
      "scenes/B.scene.json",
      `672 ${tag}: active_scene "shared" resolves by exact ID (B), not by first candidate`,
    );
    eq(
      plan.scenes.map((s) => s.path),
      ["scenes/B.scene.json", "scenes/C.scene.json", "scenes/A.scene.json"],
      `672 ${tag}: listed "shared" orders B first in both input orders`,
    );
    // Manual selection (exact path) stays valid and wins over active_scene.
    const manual = await planBuildExport(fakeSource(crossFiles(reversed)), {
      selectedStartPath: "scenes/A.scene.json",
    });
    eq(
      manual.startScenePath,
      "scenes/A.scene.json",
      `672 ${tag}: manual start selection still wins`,
    );
    // Export mode runs the same plan: no manual choice → B starts.
    const pkg = await buildBuildExportPackage(
      fakeSource(crossFiles(reversed)),
      {
        mode: "export",
        profile: "desktop",
        target: "linux",
        destination: "dist/games/cross672",
      },
    );
    eq(
      pkg.startScenePath,
      "scenes/B.scene.json",
      `672 ${tag}: export package start scene is B in both orders`,
    );
  }

  // Alias collision: two scenes share the name "dup". The listed
  // token is ambiguous and must be rejected, never first-picked.
  const dupFiles = new Map<string, Uint8Array>([
    [
      "project.json",
      enc.encode(
        JSON.stringify({
          version: "0.1",
          name: "dup672",
          scenes: ["dup", "Alpha"],
          active_scene: "Alpha",
        }),
      ),
    ],
    [
      "scenes/Alpha.scene.json",
      enc.encode(sceneJson("id-alpha", "Alpha", "a1")),
    ],
    ["scenes/One.scene.json", enc.encode(sceneJson("id-one", "dup", "o1"))],
    ["scenes/Two.scene.json", enc.encode(sceneJson("id-two", "dup", "t1"))],
  ]);
  const dupPlan = await planBuildExport(fakeSource(dupFiles));
  const diag = dupPlan.diagnostics.find(
    (d) => d.code === "ambiguous_listed_scene",
  );
  check(
    diag !== undefined,
    "672: alias collision raises ambiguous_listed_scene",
  );
  check(diag!.blocking, "672: ambiguous listed scene blocks the build");
  await rejects(
    () =>
      buildBuildExportPackage(fakeSource(dupFiles), {
        mode: "build",
        profile: "desktop",
        target: "linux",
        destination: "dist/games/dup672",
      }),
    "672: package build refuses an ambiguous listed scene",
    "Cannot build yet",
  );
}

/**
 * TASK-672 unit matrix for the shared resolver: documented
 * order ID → path → unique alias, same-category collisions
 * rejected without fallthrough, result invariant under
 * candidate reordering (A/B and B/A).
 */
function proofSceneResolver672(): void {
  eq(
    sceneFileStem("scenes/A.scene.json"),
    "A",
    "672 unit: stem of a scene path",
  );
  eq(
    sceneFileStem("plain.json"),
    "plain.json",
    "672 unit: stem of a non-scene path",
  );
  const cand = (
    path: string,
    sceneId: string | null,
    name: string | null,
  ): SceneResolutionCandidate => ({ path, sceneId, name });
  const both = (list: readonly SceneResolutionCandidate[]) => [
    list,
    [...list].reverse(),
  ];
  const resolvedPath = (
    list: readonly SceneResolutionCandidate[],
    token: string,
  ): string => {
    const r = resolveSceneToken(list, token);
    return r.kind === "resolved" ? `${r.candidate.path} via ${r.via}` : r.kind;
  };

  // ID beats alias (name) and path-beats-alias, in both orders.
  const cross = [
    cand("scenes/A.scene.json", "id-a", "shared"),
    cand("scenes/B.scene.json", "shared", "Bee"),
  ];
  for (const list of both(cross)) {
    eq(
      resolvedPath(list, "shared"),
      "scenes/B.scene.json via id",
      "672 unit: exact ID beats alias name, either order",
    );
    eq(
      resolvedPath(list, "Bee"),
      "scenes/B.scene.json via alias",
      "672 unit: unique alias name resolves",
    );
    eq(
      resolvedPath(list, "A"),
      "scenes/A.scene.json via alias",
      "672 unit: unique alias stem resolves",
    );
    eq(
      resolvedPath(list, "scenes/A.scene.json"),
      "scenes/A.scene.json via path",
      "672 unit: exact path resolves",
    );
  }
  // ID beats path: A's id is B's exact path.
  const idVsPath = [
    cand("scenes/A.scene.json", "scenes/B.scene.json", "Ay"),
    cand("scenes/B.scene.json", "id-b", "Bee"),
  ];
  for (const list of both(idVsPath)) {
    eq(
      resolvedPath(list, "scenes/B.scene.json"),
      "scenes/A.scene.json via id",
      "672 unit: exact ID beats exact path, either order",
    );
  }
  // Path beats alias: A's name is B's exact path.
  const pathVsAlias = [
    cand("scenes/A.scene.json", "id-a", "scenes/B.scene.json"),
    cand("scenes/B.scene.json", "id-b", "Bee"),
  ];
  for (const list of both(pathVsAlias)) {
    eq(
      resolvedPath(list, "scenes/B.scene.json"),
      "scenes/B.scene.json via path",
      "672 unit: exact path beats alias, either order",
    );
  }
  // Alias collision (name vs stem of another scene): ambiguous,
  // candidates sorted by path in both orders.
  const aliasClash = [
    cand("scenes/Zed.scene.json", "id-z", "x"),
    cand("scenes/x.scene.json", "id-x", "Other"),
  ];
  for (const list of both(aliasClash)) {
    const r = resolveSceneToken(list, "x");
    eq(
      r.kind,
      "ambiguous",
      "672 unit: alias name-vs-stem collision is ambiguous",
    );
    if (r.kind === "ambiguous") {
      eq(
        r.via,
        "alias",
        "672 unit: alias collision reports the alias category",
      );
      eq(
        r.candidates.map((c) => c.path),
        ["scenes/Zed.scene.json", "scenes/x.scene.json"],
        "672 unit: ambiguous candidates are path-sorted, order-invariant",
      );
    }
  }
  // ID collision: rejected, no fallthrough to the path match.
  const idClash = [
    cand("scenes/A.scene.json", "t", "Ay"),
    cand("scenes/B.scene.json", "t", "Bee"),
    cand("t", "id-c", "Cee"),
  ];
  for (const list of both(idClash)) {
    const r = resolveSceneToken(list, "t");
    eq(
      r.kind,
      "ambiguous",
      "672 unit: duplicate ID is ambiguous, no path fallthrough",
    );
    if (r.kind === "ambiguous")
      eq(r.via, "id", "672 unit: ID collision reports the id category");
  }
  // Same scene listed twice (same path) is not a collision.
  const dup = cand("scenes/A.scene.json", "id-a", "Ay");
  eq(
    resolvedPath([dup, dup], "id-a"),
    "scenes/A.scene.json via id",
    "672 unit: duplicate entry for one path still resolves",
  );
  eq(
    resolveSceneToken(cross, "ghost").kind,
    "not-found",
    "672 unit: unknown token is not-found",
  );
  eq(
    resolveSceneToken(cross, "").kind,
    "not-found",
    "672 unit: empty token is not-found",
  );
  // Null identities never match.
  const nulls = [cand("scenes/A.scene.json", null, null)];
  eq(
    resolveSceneToken(nulls, "A").kind,
    "resolved",
    "672 unit: stem alias still matches a null name/id scene",
  );
  eq(
    resolveSceneToken(nulls, "null").kind,
    "not-found",
    "672 unit: null id/name never match",
  );
}

async function proof791CampaignDependenciesPending(): Promise<void> {
  // AC1 opening facts: no campaign in the base fixture.
  const base = await planBuildExport(fakeSource(baseFiles()));
  eq(base.campaign, null, "791 plan: fixture without campaign reports null");

  // Campaign manifest: root-level levels[].id (Rust snapshot rule).
  const withCampaign = baseFiles();
  withCampaign.set(
    "campaign.json",
    enc.encode(
      JSON.stringify({
        levels: [
          { id: "id-beta", next: "id-alpha" },
          { id: "id-alpha" },
        ],
      }),
    ),
  );
  const campaignPlan = await planBuildExport(fakeSource(withCampaign));
  eq(
    campaignPlan.campaign,
    {
      path: "campaign.json",
      entryLevelId: "id-beta",
      levelIds: ["id-beta", "id-alpha"],
    },
    "791 plan: campaign detected with entry level (first id)",
  );

  // Dependency diagnostics: an unresolved dynamic-resource
  // reference blocks, naming the attempted resources/<ref>.
  const broken = baseFiles();
  const betaDoc = JSON.parse(
    dec.decode(broken.get("scenes/Beta.scene.json")!),
  ) as Record<string, unknown>;
  betaDoc.resources = ["ghost-791.png"];
  broken.set("scenes/Beta.scene.json", enc.encode(JSON.stringify(betaDoc)));
  const brokenPlan = await planBuildExport(fakeSource(broken));
  const diag = brokenPlan.diagnostics.find(
    (d) => d.code === "missing_dependency",
  );
  check(diag !== undefined, "791 plan: missing dynamic resource diagnosed");
  eq(
    diag!.originPath,
    "scenes/Beta.scene.json",
    "791 plan: missing dependency origin is the declaring scene",
  );
  check(diag!.blocking, "791 plan: missing dependency blocks");
  check(
    diag!.message.includes(`attempted "resources/ghost-791.png"`),
    "791 plan: missing dependency names the attempted resources/ path",
  );
  await rejects(
    () =>
      buildBuildExportPackage(fakeSource(broken), {
        mode: "build",
        profile: "desktop",
        target: "linux",
        destination: "dist/games/broken791",
      }),
    "791 package: missing dependency refused at packaging too",
    "Cannot build yet",
  );

  // A resolvable dynamic reference (resources/hero.bin exists)
  // produces no dependency diagnostic.
  const resolved = baseFiles();
  const alphaDoc = JSON.parse(
    dec.decode(resolved.get("scenes/Alpha.scene.json")!),
  ) as Record<string, unknown>;
  alphaDoc.resources = ["hero.bin"];
  resolved.set(
    "scenes/Alpha.scene.json",
    enc.encode(JSON.stringify(alphaDoc)),
  );
  const resolvedPlan = await planBuildExport(fakeSource(resolved));
  check(
    resolvedPlan.diagnostics.every((d) => d.code !== "missing_dependency"),
    "791 plan: resolvable resources/ reference is not diagnosed",
  );

  // AC3: the pending host request is structured, explicitly
  // unexecuted, and echoes the tracked identity verbatim.
  const pending = buildExportPendingHostRequest({
    operationId: "op-791-proof",
    revision: "f".repeat(64),
    destination: "dist/games/handoff586",
    profile: "desktop",
    target: "linux",
    startScenePath: "scenes/Beta.scene.json",
    packageSha256: "a".repeat(64),
  });
  eq(pending.status, "pending_host", "791 pending: status pending_host");
  eq(pending.executed, false, "791 pending: executed stays false");
  eq(
    pending.nativeBuildExecuted,
    false,
    "791 pending: nativeBuildExecuted stays false",
  );
  eq(pending.operationId, "op-791-proof", "791 pending: operation id echoed");
  eq(pending.revision, "f".repeat(64), "791 pending: revision echoed");
  eq(pending.target, "linux", "791 pending: linux target echoed");
}

async function main(): Promise<void> {
  proofSceneResolver672();
  await proofOrderIndependent672();
  await proofPlan();
  await proof791CampaignDependenciesPending();
  await proofFingerprintParity641();
  await proofMissingListedScene();
  proofValidation();
  await proofPackage();
  await proofChangeAndCancel();
  console.log(`build-export-handoff proof: ${assertions} assertions PASS`);
}

void main().catch((e) => {
  console.error(e instanceof Error ? (e.stack ?? e.message) : String(e));
  process.exit(1);
});
