/**
 * Headless node proof for the native-window handoff service
 * (TASK-581, PG-08 R16). Bundled and run by the shared TASK-403
 * Node runner (`node tools/pipeline-inventory/node-proofs.mjs`),
 * same harness as `project-backup.test.ts`. The Playwright spec
 * (`tests/task581-play-window.spec.ts`) covers the real GUI →
 * download → OPFS-unchanged round-trip; this layer pins the
 * package/revision contract:
 *
 * - saved current-scene: target resolves by scene_id, manifest
 *   hashes match the packaged bytes, zip round-trips
 * - snapshot: the dirty document overlays ONLY inside the
 *   package (source files untouched), a never-saved scene gets a
 *   package-only `scenes/<name>.scene.json`, missing snapshot
 *   JSON is an explicit error
 * - project-start: `active_scene` resolution, declared fallback
 *   to `scenes[]`/first file (never silent), no-scenes error
 * - command text carries the package SHA-256 + the exact
 *   `play-window --scene … --project …` invocation, and two
 *   builds of the same revision are byte-identical
 */

import {
  buildPlayWindowPackage,
  snapshotScenePath,
  type PlayWindowSource,
} from "./play-window-handoff";
import { readBackupZip, sha256Hex } from "./project-backup";

// ── tiny assertion helpers (same pattern as the other proofs) ───────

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

function fakeSource(files: ReadonlyMap<string, Uint8Array>): PlayWindowSource {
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
          version: "0.1",
          name: "handoff581",
          scenes: ["Alpha", "Beta"],
          active_scene: "Beta",
        }),
      ),
    ],
    [
      "scenes/Alpha.scene.json",
      enc.encode(sceneJson("id-alpha", "Alpha", "a1")),
    ],
    ["scenes/Beta.scene.json", enc.encode(sceneJson("id-beta", "Beta", "b1"))],
    ["resources/hero.bin", new Uint8Array([0, 1, 2, 250])],
    ["scenes/Alpha.scene.json.tmp", enc.encode("incomplete shadow")],
    ["dock-prefs.json", enc.encode('{"schemaVersion":4}')],
  ]);
}

async function proofSavedCurrentScene(): Promise<void> {
  const files = baseFiles();
  const pkg = await buildPlayWindowPackage(fakeSource(files), {
    mode: "current-scene",
    revision: "saved",
    currentSceneId: "id-alpha",
    currentSceneName: "Alpha",
  });
  eq(
    pkg.scenePath,
    "scenes/Alpha.scene.json",
    "saved current-scene: target path",
  );
  eq(pkg.sceneId, "id-alpha", "saved current-scene: target scene_id");
  eq(pkg.manifest.mode, "current-scene", "manifest: mode");
  eq(pkg.manifest.revision, "saved", "manifest: revision");
  eq(
    pkg.manifest.startResolution,
    null,
    "manifest: no start resolution for current-scene",
  );
  eq(
    pkg.manifest.targetScenePath,
    "scenes/Alpha.scene.json",
    "manifest: target path",
  );
  check(
    !pkg.manifest.files.some((f) => f.path.endsWith(".tmp")),
    "collect: .tmp shadow excluded from the package",
  );
  check(
    !pkg.manifest.files.some((f) => f.path === "dock-prefs.json"),
    "collect: editor UI prefs excluded from the package",
  );
  const zip = await readBackupZip(pkg.zipBytes);
  const packaged = zip.get("scenes/Alpha.scene.json")!;
  eq(
    await sha256Hex(packaged),
    pkg.sceneSha256,
    "hash: sceneSha256 matches the packaged scene bytes",
  );
  const entry = pkg.manifest.files.find(
    (f) => f.path === "scenes/Alpha.scene.json",
  )!;
  eq(entry.sha256, pkg.sceneSha256, "hash: manifest per-file sha256 matches");
  eq(
    await sha256Hex(pkg.zipBytes),
    pkg.packageSha256,
    "hash: package sha256 over zip bytes",
  );
  check(
    pkg.command.includes(
      `play-window --scene 'bevy2d-play-window-files/scenes/Alpha.scene.json' --project bevy2d-play-window-files`,
    ),
    "command: exact play-window invocation for the saved revision",
  );
  check(
    pkg.command.includes(pkg.packageSha256),
    "command: carries the package sha256 to verify before extracting",
  );
  const manifestInZip = JSON.parse(
    dec.decode(zip.get("play-window-handoff.json")!),
  ) as { format: string };
  eq(
    manifestInZip.format,
    "bevy2d-play-window-handoff",
    "zip: handoff manifest entry present",
  );

  const again = await buildPlayWindowPackage(fakeSource(baseFiles()), {
    mode: "current-scene",
    revision: "saved",
    currentSceneId: "id-alpha",
    currentSceneName: "Alpha",
  });
  eq(
    [...again.zipBytes],
    [...pkg.zipBytes],
    "deterministic: two builds of one revision are byte-identical",
  );
}

async function proofSnapshotOverlay(): Promise<void> {
  const files = baseFiles();
  const before = files.get("scenes/Alpha.scene.json")!;
  const snapshot = sceneJson("id-alpha", "Alpha", "dirty-marker");
  const pkg = await buildPlayWindowPackage(fakeSource(files), {
    mode: "current-scene",
    revision: "snapshot",
    snapshotSceneJson: snapshot,
  });
  eq(pkg.manifest.revision, "snapshot", "snapshot: manifest revision");
  eq(
    pkg.scenePath,
    "scenes/Alpha.scene.json",
    "snapshot: overlays the saved scene path",
  );
  const zip = await readBackupZip(pkg.zipBytes);
  check(
    dec.decode(zip.get("scenes/Alpha.scene.json")!).includes("dirty-marker"),
    "snapshot: package carries the dirty document",
  );
  eq(
    [...files.get("scenes/Alpha.scene.json")!],
    [...before],
    "snapshot: the source (OPFS) bytes are untouched",
  );
  check(
    pkg.sceneSha256 !== (await sha256Hex(before)),
    "snapshot: packaged scene differs from the saved bytes",
  );

  // Never-saved (provisional) scene: package-only new path.
  const provisional = sceneJson("id-new", "Brand New Scene!", "n1");
  const pkg2 = await buildPlayWindowPackage(fakeSource(baseFiles()), {
    mode: "current-scene",
    revision: "snapshot",
    snapshotSceneJson: provisional,
  });
  eq(
    pkg2.scenePath,
    "scenes/Brand-New-Scene.scene.json",
    "snapshot: unsaved scene lands at a sanitized package-only path",
  );
  eq(
    snapshotScenePath("  ", null),
    "scenes/snapshot.scene.json",
    "snapshot: blank name/id falls back to a safe stem",
  );

  await rejects(
    () =>
      buildPlayWindowPackage(fakeSource(baseFiles()), {
        mode: "current-scene",
        revision: "snapshot",
        snapshotSceneJson: null,
      }),
    "snapshot: missing document is an explicit error",
    "No current scene document is available",
  );
}

async function proofProjectStart(): Promise<void> {
  const byActive = await buildPlayWindowPackage(fakeSource(baseFiles()), {
    mode: "project-start",
    revision: "saved",
  });
  eq(
    byActive.scenePath,
    "scenes/Beta.scene.json",
    "project-start: active_scene wins",
  );
  eq(
    byActive.manifest.startResolution,
    'project.json active_scene "Beta"',
    "project-start: resolution recorded, not implicit",
  );

  const missing = baseFiles();
  missing.set(
    "project.json",
    enc.encode(
      JSON.stringify({
        version: "0.1",
        name: "x",
        scenes: ["Alpha"],
        active_scene: "Ghost",
      }),
    ),
  );
  const fallback = await buildPlayWindowPackage(fakeSource(missing), {
    mode: "project-start",
    revision: "saved",
  });
  eq(
    fallback.scenePath,
    "scenes/Alpha.scene.json",
    "project-start: declared fallback to scenes[]",
  );
  check(
    (fallback.manifest.startResolution ?? "").includes("does not resolve"),
    "project-start: fallback is declared in the manifest",
  );

  const noScenes = new Map<string, Uint8Array>([
    [
      "project.json",
      enc.encode(JSON.stringify({ version: "0.1", name: "empty", scenes: [] })),
    ],
  ]);
  await rejects(
    () =>
      buildPlayWindowPackage(fakeSource(noScenes), {
        mode: "project-start",
        revision: "saved",
      }),
    "project-start: a project with no scenes is an explicit error",
    "no scene files to start from",
  );

  await rejects(
    () =>
      buildPlayWindowPackage(fakeSource(baseFiles()), {
        mode: "current-scene",
        revision: "saved",
        currentSceneId: "id-ghost",
        currentSceneName: "Ghost",
      }),
    "saved current-scene: unknown scene is an explicit error (save or snapshot first)",
    "save the scene first, or use a temporary snapshot",
  );
}

/**
 * TASK-672 (R25-02): "shared" is A's name but B's scene_id.
 * Exact ID must win over alias in both candidate orders; the
 * old mixed `find` picked whichever candidate came first.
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
  const project: [string, Uint8Array] = [
    "project.json",
    enc.encode(
      JSON.stringify({
        version: "0.1",
        name: "cross672",
        scenes: ["shared"],
        active_scene: "shared",
      }),
    ),
  ];
  return new Map<string, Uint8Array>(
    reversed ? [project, b, a] : [project, a, b],
  );
}

async function proofOrderIndependent672(): Promise<void> {
  for (const reversed of [false, true]) {
    const tag = reversed ? "B/A" : "A/B";
    const byActive = await buildPlayWindowPackage(
      fakeSource(crossFiles(reversed)),
      { mode: "project-start", revision: "saved" },
    );
    eq(
      byActive.scenePath,
      "scenes/B.scene.json",
      `672 ${tag}: active_scene resolves by exact ID (B) in both orders`,
    );
    const byId = await buildPlayWindowPackage(
      fakeSource(crossFiles(reversed)),
      {
        mode: "current-scene",
        revision: "saved",
        currentSceneId: "shared",
        currentSceneName: "Bee",
      },
    );
    eq(
      byId.scenePath,
      "scenes/B.scene.json",
      `672 ${tag}: current-scene by id selects B in both orders`,
    );
    const manual = await buildPlayWindowPackage(
      fakeSource(crossFiles(reversed)),
      {
        mode: "current-scene",
        revision: "saved",
        currentSceneId: "id-a",
        currentSceneName: "shared",
      },
    );
    eq(
      manual.scenePath,
      "scenes/A.scene.json",
      `672 ${tag}: valid current-scene selection is maintained`,
    );
  }

  // Alias collision: active_scene "dup" matches two scene names.
  // It must be rejected as ambiguous (recorded fallback), never
  // resolved to whichever candidate came first.
  const dupFiles = new Map<string, Uint8Array>([
    [
      "project.json",
      enc.encode(
        JSON.stringify({
          version: "0.1",
          name: "dup672",
          scenes: ["dup", "Alpha"],
          active_scene: "dup",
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
  for (const reversed of [false, true]) {
    const files = reversed ? new Map([...dupFiles].reverse()) : dupFiles;
    const pkg = await buildPlayWindowPackage(fakeSource(files), {
      mode: "project-start",
      revision: "saved",
    });
    const tag = reversed ? "B/A" : "A/B";
    eq(
      pkg.scenePath,
      "scenes/Alpha.scene.json",
      `672 ${tag}: ambiguous alias falls back to the first resolvable listed scene`,
    );
    check(
      (pkg.manifest.startResolution ?? "").includes("ambiguous"),
      `672 ${tag}: alias collision is recorded in startResolution`,
    );
  }
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofOrderIndependent672();
  await proofSavedCurrentScene();
  await proofSnapshotOverlay();
  await proofProjectStart();
  console.log(
    `PLAY-WINDOW-HANDOFF NODE PROOF: PASS (${assertions} assertions)`,
  );
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
