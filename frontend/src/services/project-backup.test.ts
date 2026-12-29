/**
 * Headless node proof for the project backup service (TASK-523,
 * DIST-04). Bundled and run by the shared TASK-403 Node runner
 * (`node tools/pipeline-inventory/node-proofs.mjs`), same harness
 * as the other `*.test.ts` proofs. The Playwright spec
 * (`tests/task523-project-backup.spec.ts`) covers the real OPFS
 * round-trip; this layer pins the format/validation contract:
 *
 * - deterministic zip (two builds byte-identical) + round-trip
 *   with binary bytes preserved exactly
 * - whole-set validation rejects: CRC corruption, SHA-256/size
 *   mismatch, missing manifest/file, unlisted entry, duplicate
 *   and case-insensitive-colliding paths, zip-slip paths
 *   (`../`, absolute, backslash), missing/invalid project.json,
 *   non-JSON `.json` entries
 * - collect names `.tmp` shadows and a dirty scene as excluded,
 *   and folds a dirty code draft over the persisted source
 * - restore writes only the validated set and deletes stale
 *   destination files not in the backup
 */

import {
  assertSafeBackupPath,
  buildDeterministicZip,
  buildProjectBackupZip,
  collectBackup,
  crc32,
  readBackupZip,
  restoreProjectFiles,
  validateBackup,
  type ValidatedBackup,
} from "./project-backup";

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

function projectFiles(): Map<string, Uint8Array> {
  return new Map<string, Uint8Array>([
    [
      "project.json",
      enc.encode(
        JSON.stringify({
          version: "0.1",
          name: "backup523",
          scenes: ["A", "B"],
          schemas: [],
          active_scene: "A",
          scene_assets: [],
          worlds: [],
          active_world: null,
        }),
      ),
    ],
    [
      "scenes/A.scene.json",
      enc.encode('{"version":"1","scene_id":"a","name":"A","entities":[]}'),
    ],
    [
      "scenes/B.scene.json",
      enc.encode('{"version":"1","scene_id":"b","name":"B","entities":[]}'),
    ],
    // Binary asset bytes must survive bit-exact (AC1 hashes).
    ["resources/hero.bin", new Uint8Array([0, 1, 2, 250, 251, 252, 10, 13])],
    ["sources/main.rs", enc.encode("// persisted\n")],
  ]);
}

async function validBackup(): Promise<ValidatedBackup> {
  const zip = await buildProjectBackupZip(projectFiles());
  return validateBackup(zip);
}

// ── zip codec ────────────────────────────────────────────────────────

async function proofZipCodec(): Promise<void> {
  eq(crc32(enc.encode("123456789")), 0xcbf43926, "zip: CRC-32 known vector");

  const files = projectFiles();
  const zipA = await buildProjectBackupZip(files);
  const zipB = await buildProjectBackupZip(projectFiles());
  eq(
    [...zipA],
    [...zipB],
    "zip: two builds of the same snapshot are byte-identical (TASK-40 determinism)",
  );

  const entries = await readBackupZip(zipA);
  eq(
    [...entries.keys()].sort(),
    [
      "backup-manifest.json",
      "project.json",
      "resources/hero.bin",
      "scenes/A.scene.json",
      "scenes/B.scene.json",
      "sources/main.rs",
    ],
    "zip: entries are the project files plus the manifest",
  );
  eq(
    [...(entries.get("resources/hero.bin") ?? [])],
    [0, 1, 2, 250, 251, 252, 10, 13],
    "zip: binary asset bytes survive bit-exact",
  );

  const validated = await validateBackup(zipA);
  eq(
    validated.manifest.format,
    "bevy2d-project-backup",
    "manifest: format declared",
  );
  eq(validated.manifest.version, 1, "manifest: version declared");
  eq(validated.files.size, 5, "validate: project file set complete");
  eq(
    validated.manifest.codeDraft,
    null,
    "validate: no code draft when none was dirty",
  );

  // Path guard (TASK-40 slip probe).
  for (const bad of [
    "../evil.txt",
    "a/../../b",
    "/abs.txt",
    "a\\b.txt",
    "a//b",
    "./a",
    "C:/x",
    "dir/",
  ]) {
    let threw = false;
    try {
      assertSafeBackupPath(bad);
    } catch {
      threw = true;
    }
    check(threw, `path guard rejects "${bad}"`);
  }
  assertSafeBackupPath("scenes/main.scene.json");
  check(true, "path guard accepts a normal project path");
}

// ── validation rejects ───────────────────────────────────────────────

async function proofValidationRejects(): Promise<void> {
  const good = await buildProjectBackupZip(projectFiles());

  // CRC corruption: flip a payload byte inside the zip (byte-wise
  // search — a decoded-string index would drift past the binary entry).
  const corrupted = new Uint8Array(good);
  const needle = enc.encode("scene_id");
  let sceneAt = -1;
  outer: for (let i = 0; i + needle.length < corrupted.length; i += 1) {
    for (let j = 0; j < needle.length; j += 1) {
      if (corrupted[i + j] !== needle[j]) continue outer;
    }
    sceneAt = i;
    break;
  }
  check(sceneAt >= 0, "corrupt fixture locates the scene payload");
  corrupted[sceneAt + 10] ^= 0xff;
  await rejects(
    () => validateBackup(corrupted),
    "validate: CRC-corrupted entry rejected",
    "CRC",
  );

  // Truncated zip.
  await rejects(
    () => validateBackup(good.subarray(0, good.length - 30)),
    "validate: truncated zip rejected",
    "ZIP",
  );

  // Zip without manifest (hand-built entries only).
  const noManifest = buildDeterministicZip([
    { path: "project.json", data: projectFiles().get("project.json")! },
  ]);
  await rejects(
    () => validateBackup(noManifest),
    "validate: missing manifest rejected",
    "backup-manifest.json",
  );

  // Manifest present but a listed file is missing from the zip.
  const entries = await readBackupZip(good);
  const missing = buildDeterministicZip(
    [...entries.entries()]
      .filter(([path]) => path !== "scenes/B.scene.json")
      .map(([path, data]) => ({ path, data })),
  );
  await rejects(
    () => validateBackup(missing),
    "validate: manifest file missing from zip rejected",
    "missing from zip",
  );

  // Unlisted extra entry.
  const extra = buildDeterministicZip([
    ...[...entries.entries()].map(([path, data]) => ({ path, data })),
    { path: "evil.txt", data: enc.encode("x") },
  ]);
  await rejects(
    () => validateBackup(extra),
    "validate: unlisted zip entry rejected",
    "not listed in manifest",
  );

  // SHA-256 mismatch: rebuild manifest over different bytes for one path.
  const tampered = projectFiles();
  const tamperZip = await buildProjectBackupZip(tampered);
  const tamperEntries = await readBackupZip(tamperZip);
  const hero = tamperEntries.get("resources/hero.bin")!;
  hero[0] = 99; // same length, different bytes; CRC in zip is rebuilt below
  const retampered = buildDeterministicZip(
    [...tamperEntries.entries()].map(([path, data]) => ({ path, data })),
  );
  await rejects(
    () => validateBackup(retampered),
    "validate: SHA-256 mismatch rejected even with a fresh CRC",
    "SHA-256 mismatch",
  );

  // Zip-slip entry. Built with a raw local writer (the production
  // writer refuses the path itself) so the READER guard is exercised.
  const rawZip = (
    list: ReadonlyArray<{ path: string; data: Uint8Array }>,
  ): Uint8Array => {
    const chunks: Uint8Array[] = [];
    const central: Uint8Array[] = [];
    let offset = 0;
    const push = (c: Uint8Array): void => {
      chunks.push(c);
      offset += c.length;
    };
    for (const e of list) {
      const name = enc.encode(e.path);
      const crc = crc32(e.data);
      const at = offset;
      const local = new DataView(new ArrayBuffer(30));
      local.setUint32(0, 0x04034b50, true);
      local.setUint32(14, crc, true);
      local.setUint32(18, e.data.length, true);
      local.setUint32(22, e.data.length, true);
      local.setUint16(26, name.length, true);
      push(new Uint8Array(local.buffer));
      push(name);
      push(e.data);
      const cen = new DataView(new ArrayBuffer(46));
      cen.setUint32(0, 0x02014b50, true);
      cen.setUint32(16, crc, true);
      cen.setUint32(20, e.data.length, true);
      cen.setUint32(24, e.data.length, true);
      cen.setUint16(28, name.length, true);
      cen.setUint32(42, at, true);
      central.push(new Uint8Array(cen.buffer), name);
    }
    const centralStart = offset;
    let centralSize = 0;
    for (const c of central) {
      push(c);
      centralSize += c.length;
    }
    const end = new DataView(new ArrayBuffer(22));
    end.setUint32(0, 0x06054b50, true);
    end.setUint16(8, list.length, true);
    end.setUint16(10, list.length, true);
    end.setUint32(12, centralSize, true);
    end.setUint32(16, centralStart, true);
    push(new Uint8Array(end.buffer));
    const out = new Uint8Array(offset);
    let pos = 0;
    for (const c of chunks) {
      out.set(c, pos);
      pos += c.length;
    }
    return out;
  };
  const slip = rawZip([
    { path: "project.json", data: projectFiles().get("project.json")! },
    { path: "../evil.txt", data: enc.encode("x") },
  ]);
  await rejects(
    () => validateBackup(slip),
    "validate: zip-slip entry rejected",
    "escapes the project root",
  );

  // Case-insensitive collision.
  const collide = buildDeterministicZip([
    { path: "scenes/A.scene.json", data: enc.encode("{}") },
    { path: "scenes/a.scene.json", data: enc.encode("{}") },
  ]);
  await rejects(
    () => validateBackup(collide),
    "validate: case-insensitive path collision rejected",
    "collide case-insensitively",
  );

  // Duplicate entry.
  const dup = buildDeterministicZip([
    { path: "project.json", data: enc.encode("{}") },
    { path: "project.json", data: enc.encode("{}") },
  ]);
  await rejects(
    () => validateBackup(dup),
    "validate: duplicate entry rejected",
    "duplicate entry",
  );

  // Backup without project.json (manifest rebuilt over the rest).
  const noProject = projectFiles();
  noProject.delete("project.json");
  const noProjectZip = await buildProjectBackupZip(noProject);
  await rejects(
    () => validateBackup(noProjectZip),
    "validate: backup without project.json rejected",
    "no project.json",
  );

  // Non-JSON .json entry.
  const badJson = projectFiles();
  badJson.set("scenes/A.scene.json", enc.encode("{not json"));
  const badJsonZip = await buildProjectBackupZip(badJson);
  await rejects(
    () => validateBackup(badJsonZip),
    "validate: unparseable .json entry rejected",
    "not valid JSON",
  );
}

// ── collect: exclusions + code draft ────────────────────────────────

async function proofCollect(): Promise<void> {
  const onDisk = projectFiles();
  onDisk.set("scenes/A.scene.json.tmp", enc.encode('{"partial"'));
  onDisk.set("backup-manifest.json", enc.encode('{"stale":true}'));
  onDisk.set("dock-prefs.json", enc.encode('{"schemaVersion":4}'));
  const source = {
    listTree: async () => [...onDisk.keys()],
    loadBinary: async (path: string) => onDisk.get(path)!,
  };

  const collected = await collectBackup(source, {
    codeDraft: {
      opfsPath: "sources/main.rs",
      content: "// DRAFT523 unsaved\n",
      dirty: true,
    },
    excluded: [
      {
        reason:
          'unsaved changes in scene "A" live only in the editor session until the scene is saved',
      },
    ],
  });
  check(
    collected.codeDraftIncluded,
    "collect: dirty code draft folds into the snapshot",
  );
  eq(
    dec.decode(collected.files.get("sources/main.rs")!),
    "// DRAFT523 unsaved\n",
    "collect: draft text replaces the persisted source bytes",
  );
  check(
    !collected.files.has("scenes/A.scene.json.tmp"),
    "collect: .tmp shadow is not copied",
  );
  check(
    !collected.files.has("backup-manifest.json"),
    "collect: stale manifest is not copied as a project file",
  );
  check(
    !collected.files.has("dock-prefs.json"),
    "collect: editor UI prefs (dock-prefs.json) are not project data",
  );
  eq(
    collected.excluded.map((e) => e.path ?? "(scene)"),
    [
      "backup-manifest.json",
      "dock-prefs.json",
      "scenes/A.scene.json.tmp",
      "(scene)",
    ],
    "collect: every exclusion is named (dirty scene, stale manifest, UI prefs, .tmp)",
  );

  const zip = await buildProjectBackupZip(collected.files, {
    codeDraft: {
      opfsPath: "sources/main.rs",
      content: "// DRAFT523 unsaved\n",
      dirty: true,
    },
    codeDraftIncluded: collected.codeDraftIncluded,
    excluded: collected.excluded,
  });
  const validated = await validateBackup(zip);
  eq(
    validated.manifest.codeDraft,
    { path: "sources/main.rs" },
    "manifest: included code draft is declared",
  );
  eq(
    dec.decode(validated.files.get("sources/main.rs")!),
    "// DRAFT523 unsaved\n",
    "round-trip: restored source is the draft, not the last save",
  );

  // A clean draft does not override (persisted bytes already equal it).
  const clean = await collectBackup(source, {
    codeDraft: {
      opfsPath: "sources/main.rs",
      content: "// persisted\n",
      dirty: false,
    },
  });
  check(
    !clean.codeDraftIncluded,
    "collect: clean draft does not claim inclusion",
  );
}

// ── restore into a fake destination ─────────────────────────────────

async function proofRestore(): Promise<void> {
  const validated = await validBackup();
  const dest = new Map<string, Uint8Array>([
    ["project.json", enc.encode('{"version":"0.1","scenes":["Old"]}')],
    ["scenes/Old.scene.json", enc.encode('{"version":"1","name":"Old"}')],
    ["resources/hero.bin", new Uint8Array([9, 9, 9])],
    ["dock-prefs.json", enc.encode('{"schemaVersion":4}')],
  ]);
  const result = await restoreProjectFiles(
    {
      listTree: async () => [...dest.keys()],
      saveBinary: async (path, bytes) => {
        dest.set(path, new Uint8Array(bytes));
      },
      deleteFile: async (path) => {
        dest.delete(path);
      },
    },
    validated,
  );
  eq(result.written, 5, "restore: every backup file written");
  eq(result.deleted, 1, "restore: stale destination scene deleted");
  eq(
    [...dest.keys()].sort(),
    [...validated.files.keys(), "dock-prefs.json"].sort(),
    "restore: destination holds the backup set plus preserved UI prefs",
  );
  eq(
    dec.decode(dest.get("dock-prefs.json")!),
    '{"schemaVersion":4}',
    "restore: dock-prefs.json survives a project replacement untouched",
  );
  eq(
    [...(dest.get("resources/hero.bin") ?? [])],
    [0, 1, 2, 250, 251, 252, 10, 13],
    "restore: binary bytes bit-exact after round-trip",
  );
}

// ── main ─────────────────────────────────────────────────────────────

async function main(): Promise<void> {
  await proofZipCodec();
  await proofValidationRejects();
  await proofCollect();
  await proofRestore();
  console.log(`PROJECT-BACKUP NODE PROOF: PASS (${assertions} assertions)`);
}

main().catch((cause: unknown) => {
  console.error(
    cause instanceof Error ? (cause.stack ?? cause.message) : String(cause),
  );
  process.exit(1);
});
