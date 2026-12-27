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
  BuildExportCancelledError,
  planBuildExport,
  validateBuildDestination,
  validateBuildId,
  validateStorageSpace,
  type BuildExportSource,
} from "./build-export-handoff";
import { readBackupZip, sha256Hex } from "./project-backup";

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
    ["scenes/Gamma.scene.json", enc.encode(sceneJson("id-gamma", "Gamma", "g1"))],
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
  eq(plan.startScenePath, "scenes/Beta.scene.json", "plan: active_scene resolves");
  check(
    (plan.startResolution ?? "").includes("active_scene"),
    "plan: start resolution recorded",
  );
  const beta = plan.scenes[0];
  eq(beta.shortVersion, beta.sha256.slice(0, 8), "plan: short version is sha prefix");
  eq(beta.bytes, files.get("scenes/Beta.scene.json")!.length, "plan: scene bytes");
  check(beta.isStart, "plan: start row flagged");
  const expectedEstimate = [...files.entries()]
    .filter(([p]) => !p.endsWith(".tmp") && p !== "dock-prefs.json")
    .reduce((sum, [, b]) => sum + b.length, 0);
  eq(plan.estimateBytes, expectedEstimate, "plan: estimate sums collected files only");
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
  eq(diag!.originPath, "project.json", "missing listed scene: origin is project.json");
  eq(diag!.originRef, "scenes[1]", "missing listed scene: origin ref scenes[1]");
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
  eq(validateStorageSpace(100, null, null), null, "space: unknown quota does not block");
  eq(validateBuildId("a".repeat(64)), null, "build id: 64-hex accepted");
  eq(validateBuildId("fingerprint-test-586"), null, "build id: fingerprint token accepted");
  eq(validateBuildId("")?.code, "build_id_empty", "build id: empty refused");
  eq(validateBuildId("a b")?.code, "build_id_invalid", "build id: spaces refused");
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
  eq(pkg.manifest.format, "bevy2d-build-export-handoff", "package: manifest format");
  eq(pkg.startScenePath, "scenes/Alpha.scene.json", "package: chosen start scene wins");
  eq(pkg.changedDuringBuild, false, "package: stable source unchanged");
  eq(pkg.changedSinceOpened, false, "package: no opened fingerprint, no change claim");
  check(
    pkg.commands.build.includes(
      "./scripts/build-game.sh build --project-dir bevy2d-build-files --out 'dist/games/handoff586'",
    ),
    "package: build command exact",
  );
  check(
    pkg.commands.buildRun.includes("--start-scene 'scenes/Alpha.scene.json' --run"),
    "package: build&run command carries --run",
  );
  check(
    pkg.commands.build.includes(pkg.packageSha256),
    "package: build command carries package sha256",
  );
  eq(pkg.commands.openFolder, "xdg-open 'dist/games/handoff586'", "package: open-folder command");
  const exportCmd = buildExportCommand({
    buildDir: "dist/games/handoff586",
    outTar: "dist/games/handoff586.tar.gz",
    buildId: "b".repeat(64),
  });
  check(
    exportCmd.includes(`./scripts/export-game.sh export --build-dir 'dist/games/handoff586' --out 'dist/games/handoff586.tar.gz' --id '${"b".repeat(64)}'`),
    "package: export command binds the immutable id",
  );

  const unzipped = await readBackupZip(pkg.zipBytes);
  const manifest = JSON.parse(
    dec.decode(unzipped.get("build-export-handoff.json")!),
  );
  eq(manifest.destination, "dist/games/handoff586", "package: manifest destination");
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

async function main(): Promise<void> {
  await proofPlan();
  await proofFingerprintParity641();
  await proofMissingListedScene();
  proofValidation();
  await proofPackage();
  await proofChangeAndCancel();
  console.log(`build-export-handoff proof: ${assertions} assertions PASS`);
}

void main().catch((e) => {
  console.error(e instanceof Error ? e.stack ?? e.message : String(e));
  process.exit(1);
});
