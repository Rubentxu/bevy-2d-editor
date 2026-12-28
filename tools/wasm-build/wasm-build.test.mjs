// Tests for the WASM packaging oracle (TASK-243). Everything runs against a
// temporary fixture workspace with a fake command runner: no cargo, no npm,
// no network. Run: node --test tools/wasm-build/wasm-build.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";
import { test } from "node:test";
import {
  computeStamp,
  ensurePackaged,
  findWasmOptBinDir,
  hashManifests,
  optimizerIdentityString,
  parsePackagingProfileFlags,
  parseStamp,
  resolveOptimizerIdentity,
  resolveWasmOpt,
  verifyPackaged,
} from "./wasm-build.mjs";

const VERSIONS = { wasmPack: "wasm-pack 0.13.0", rustc: "rustc 1.85.0" };

function makeFixture(t) {
  const root = mkdtempSync(join(tmpdir(), "wasm-build-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const write = (rel, content) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, content);
  };
  write("Cargo.toml", "[workspace]\nmembers = [\"crates/a\"]\n");
  write(".cargo/config.toml", "[build]\n");
  write("crates/a/Cargo.toml", "[package]\nname = \"a\"\n");
  write("crates/b/Cargo.toml", "[package]\nname = \"b\"\n");
  write("frontend/package.json", "{\"name\":\"frontend\"}\n");
  write("raw-source.txt", "raw-v1");
  const targetDir = join(root, "target");
  const rawArtifact = join(targetDir, "wasm32-unknown-unknown", "release", "editor_application.wasm");
  const calls = [];
  const run = (argv, opts = {}) => {
    calls.push({ argv, cwd: opts.cwd });
    const cmd = argv.join(" ");
    if (cmd.includes("cargo metadata")) return JSON.stringify({ target_directory: targetDir });
    if (cmd.includes("cargo build")) {
      mkdirSync(join(rawArtifact, ".."), { recursive: true });
      writeFileSync(rawArtifact, readFileSync(join(root, "raw-source.txt"), "utf8"));
      return "";
    }
    if (cmd.includes("npm run build:wasm")) {
      const wasmDir = join(root, "frontend", "src", "wasm");
      mkdirSync(wasmDir, { recursive: true });
      const raw = readFileSync(rawArtifact, "utf8");
      writeFileSync(join(wasmDir, "editor_application_bg.wasm"), `bg(${raw})`);
      writeFileSync(join(wasmDir, "editor_application.js"), `js(${raw})`);
      writeFileSync(join(wasmDir, "editor_application.d.ts"), `declare const x: string;\n`);
      writeFileSync(join(wasmDir, "editor_application_bg.wasm.d.ts"), `declare const y: number;\n`);
      writeFileSync(join(wasmDir, "package.json"), "{\"name\":\"wasm\"}\n");
      return "";
    }
    if (cmd.includes("wasm-opt --version")) return "wasm-opt version 133\n";
    if (cmd.includes("wasm-pack --version")) return VERSIONS.wasmPack + "\n";
    if (cmd.includes("rustc --version")) return VERSIONS.rustc + "\n";
    throw new Error(`unexpected command: ${cmd}`);
  };
  const deps = { run, prefix: [], log: () => {}, wasmOpt: { source: "path", binDir: null } };
  const npmRuns = () => calls.filter((c) => c.argv.join(" ").includes("npm run build:wasm")).length;
  return { root, write, deps, npmRuns, rawArtifact, calls };
}

const append = (root, rel, text) => writeFileSync(join(root, rel), readFileSync(join(root, rel), "utf8") + text);

test("first ensure packages and writes a stamp that verifies", (t) => {
  const f = makeFixture(t);
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.repackaged, true);
  assert.equal(result.rebuiltCargo, true);
  assert.ok(existsSync(join(f.root, "frontend", "src", "wasm", ".pipeline-stamp")));
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, true, `expected fresh, got reasons ${v.reasons}`);
});

test("second ensure with no changes skips repackaging but still runs cargo", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.repackaged, false);
  assert.equal(result.rebuiltCargo, false);
  assert.equal(f.npmRuns(), 1);
});

test("manifest change is detected as invalidation and triggers repackage", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  append(f.root, "crates/a/Cargo.toml", "# dependency bump\n");
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("manifests"), `reasons=${v.reasons}`);
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.repackaged, true);
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("frontend package.json change invalidates the packaged artifact", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  append(f.root, "frontend/package.json", "\n");
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("frontend-package-json"), `reasons=${v.reasons}`);
});

test("tampered packaged wasm is detected as a stale artifact", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  append(f.root, "frontend/src/wasm/editor_application_bg.wasm", "X");
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("packaged-bg-wasm"), `reasons=${v.reasons}`);
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.repackaged, true);
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("corrupted stamp line is detected", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const stampPath = join(f.root, "frontend", "src", "wasm", ".pipeline-stamp");
  const lines = readFileSync(stampPath, "utf8").split("\n");
  lines[0] = "0".repeat(64);
  writeFileSync(stampPath, lines.join("\n"));
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("cargo-artifact"), `reasons=${v.reasons}`);
});

test("missing packaged file fails verification", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  rmSync(join(f.root, "frontend", "src", "wasm", "editor_application.js"));
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("packaged-js"), `reasons=${v.reasons}`);
});

test("whitespace-only .d.ts reformat keeps the artifact fresh", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  writeFileSync(
    join(f.root, "frontend/src/wasm/editor_application.d.ts"),
    "declare   const\n\tx : string ;\r\n",
  );
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, true, `reasons=${v.reasons}`);
  assert.equal(ensurePackaged(f.root, f.deps).repackaged, false);
});

test("cargo rebuild (changed raw artifact) forces repackage", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  f.write("raw-source.txt", "raw-v2");
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.rebuiltCargo, true);
  assert.equal(result.repackaged, true);
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("ensure builds the release cargo artifact (TASK-306)", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const cargoBuild = f.calls.find((c) => c.argv.join(" ").includes("cargo build"));
  assert.ok(cargoBuild, "expected a cargo build call");
  assert.ok(cargoBuild.argv.includes("--release"), `cargo argv=${cargoBuild.argv}`);
  assert.ok(existsSync(f.rawArtifact), "release raw artifact should exist after ensure");
  assert.ok(f.rawArtifact.includes(join("wasm32-unknown-unknown", "release")));
  const npm = f.calls.find((c) => c.argv.join(" ").includes("npm run build:wasm"));
  assert.ok(npm && !npm.argv.includes("--no-opt"), "path wasm-opt needs no --no-opt fallback");
});

test("ensure with missing wasm-opt falls back to --no-opt but still packages (TASK-306)", (t) => {
  const f = makeFixture(t);
  const deps = { ...f.deps, wasmOpt: { source: "missing", binDir: null } };
  const result = ensurePackaged(f.root, deps);
  assert.equal(result.repackaged, true);
  assert.equal(result.wasmOpt.source, "missing");
  const npm = f.calls.find((c) => c.argv.join(" ").includes("npm run build:wasm"));
  assert.ok(npm && npm.argv.includes("--no-opt"), `npm argv=${npm?.argv}`);
  assert.equal(verifyPackaged(f.root, deps).ok, true);
});

test("findWasmOptBinDir picks the newest toolchain install that ships the binary (TASK-306)", (t) => {
  const root = mkdtempSync(join(tmpdir(), "wasm-opt-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const mk = (rel) => {
    const path = join(root, rel);
    mkdirSync(join(path, ".."), { recursive: true });
    writeFileSync(path, "bin");
  };
  mk("132/bin/wasm-opt");
  mk("133/bin/wasm-opt");
  mkdirSync(join(root, "999"), { recursive: true });
  assert.equal(findWasmOptBinDir(root), join(root, "133", "bin"));
  assert.equal(findWasmOptBinDir(join(root, "absent")), null);
});

test("resolveWasmOpt prefers PATH, then toolchain, then missing (TASK-306)", (t) => {
  const root = mkdtempSync(join(tmpdir(), "wasm-opt-test-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  const binDir = join(root, "133", "bin");
  mkdirSync(binDir, { recursive: true });
  writeFileSync(join(binDir, "wasm-opt"), "bin");
  const okRun = () => "wasm-opt version 133\n";
  const failRun = () => {
    throw new Error("exit 126");
  };
  assert.deepEqual(resolveWasmOpt({ run: okRun, prefix: [], binaryenInstallsDir: root }), {
    source: "path",
    binDir: null,
  });
  assert.deepEqual(resolveWasmOpt({ run: failRun, prefix: [], binaryenInstallsDir: root }), {
    source: "toolchain",
    binDir,
  });
  assert.deepEqual(
    resolveWasmOpt({ run: failRun, prefix: [], binaryenInstallsDir: join(root, "absent") }),
    { source: "missing", binDir: null },
  );
});

const PROFILE_TOML =
  '[package]\nname = "editor-wasm"\n\n[package.metadata.wasm-pack.profile.release]\nwasm-opt = ["-Oz", "--enable-bulk-memory", "--enable-nontrapping-float-to-int"]\n';
const PROFILE_FLAGS = ["-Oz", "--enable-bulk-memory", "--enable-nontrapping-float-to-int"];

function stampLines(root) {
  return readFileSync(join(root, "frontend", "src", "wasm", ".pipeline-stamp"), "utf8").replace(/\n+$/, "").split("\n");
}

test("optimizer identity string is deterministic and sensitive to every component (TASK-706)", () => {
  const base = { state: "available", source: "path", mode: "optimized", version: "wasm-opt version 133", flags: PROFILE_FLAGS };
  const identity = optimizerIdentityString(base);
  assert.equal(optimizerIdentityString(base), identity);
  assert.match(identity, /^v1\|state=available\|source=path\|mode=optimized\|version=wasm-opt version 133\|flags=-Oz,/);
  for (const changed of [
    { ...base, state: "missing" },
    { ...base, source: "toolchain" },
    { ...base, mode: "no-opt" },
    { ...base, version: "wasm-opt version 134" },
    { ...base, version: null },
    { ...base, flags: ["-O2"] },
    { ...base, flags: [] },
  ]) {
    assert.notEqual(optimizerIdentityString(changed), identity, `expected different identity for ${JSON.stringify(changed)}`);
  }
});

test("computeStamp/parseStamp round-trip v1 (10 lines) and v2 (11 lines) (TASK-706)", () => {
  const sigs = { wsign: "w", jsign: "j", dsign: "d", bsign: "b", psign: "p" };
  const base = { artifactHash: "a", wasmPackVersion: "wp", rustcVersion: "rs", frontendPkgHash: "f", manifestHash: "m", sigs };
  const v1 = computeStamp(base);
  assert.equal(v1.trim().split("\n").length, 10);
  assert.equal(parseStamp(v1).length, 10);
  const identity = "v1|state=missing|source=missing|mode=no-opt|version=|flags=-Oz";
  const v2 = computeStamp({ ...base, optimizerIdentity: identity });
  assert.equal(v2.trim().split("\n").length, 11);
  assert.equal(parseStamp(v2).length, 11);
  assert.equal(parseStamp(v2)[10], identity);
  assert.equal(parseStamp("only\ntwo\n"), null);
});

test("stamp v2 carries the optimizer identity; a valid hit needs no repackage (TASK-706)", (t) => {
  const f = makeFixture(t);
  f.write("crates/editor-wasm/Cargo.toml", PROFILE_TOML);
  const first = ensurePackaged(f.root, f.deps);
  assert.equal(first.repackaged, true);
  assert.equal(first.optimizer.mode, "optimized");
  assert.equal(first.optimizer.optimal, true);
  assert.deepEqual(first.optimizer.flags, PROFILE_FLAGS);
  const lines = stampLines(f.root);
  assert.equal(lines.length, 11);
  assert.equal(lines[10], first.optimizer.identity);
  assert.match(lines[10], /state=available/);
  assert.match(lines[10], /version=wasm-opt version 133/);
  assert.match(lines[10], /flags=-Oz,--enable-bulk-memory,--enable-nontrapping-float-to-int/);
  // Warm cache hit: identical optimizer resolution verifies and skips.
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, true, `reasons=${v.reasons}`);
  assert.equal(v.optimal, true);
  assert.deepEqual(v.warnings, []);
  const second = ensurePackaged(f.root, f.deps);
  assert.equal(second.repackaged, false);
  assert.equal(second.optimizer.identity, first.optimizer.identity);
  assert.equal(f.npmRuns(), 1);
});

test("legacy 10-line stamp conservatively never verifies and is upgraded once (TASK-706)", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const stampPath = join(f.root, "frontend", "src", "wasm", ".pipeline-stamp");
  const lines = stampLines(f.root);
  assert.equal(lines.length, 11);
  writeFileSync(stampPath, lines.slice(0, 10).join("\n") + "\n");
  const v = verifyPackaged(f.root, f.deps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("optimizer-identity"), `reasons=${v.reasons}`);
  const result = ensurePackaged(f.root, f.deps);
  assert.equal(result.repackaged, true);
  assert.equal(stampLines(f.root).length, 11);
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("missing -> available invalidates; no-opt never certifies an optimal release (TASK-706)", (t) => {
  const f = makeFixture(t);
  const missingDeps = { ...f.deps, wasmOpt: { source: "missing", binDir: null } };
  const first = ensurePackaged(f.root, missingDeps);
  assert.equal(first.repackaged, true);
  assert.equal(first.optimizer.mode, "no-opt");
  assert.equal(first.optimizer.state, "missing");
  assert.equal(stampLines(f.root)[10], first.optimizer.identity);
  // Fresh but not optimal: verify stays ok for freshness, optimal=false.
  const vMissing = verifyPackaged(f.root, missingDeps);
  assert.equal(vMissing.ok, true, `reasons=${vMissing.reasons}`);
  assert.equal(vMissing.optimal, false);
  assert.match(vMissing.warnings.join(" "), /does NOT certify an optimal release/);
  // wasm-opt appears: the no-opt stamp must not hit.
  const vNow = verifyPackaged(f.root, f.deps);
  assert.equal(vNow.ok, false);
  assert.ok(vNow.reasons.includes("optimizer-identity"), `reasons=${vNow.reasons}`);
  const second = ensurePackaged(f.root, f.deps);
  assert.equal(second.repackaged, true);
  assert.equal(second.optimizer.mode, "optimized");
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("available -> missing invalidates and repackages --no-opt (TASK-706)", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const missingDeps = { ...f.deps, wasmOpt: { source: "missing", binDir: null } };
  const v = verifyPackaged(f.root, missingDeps);
  assert.equal(v.ok, false);
  assert.ok(v.reasons.includes("optimizer-identity"), `reasons=${v.reasons}`);
  const result = ensurePackaged(f.root, missingDeps);
  assert.equal(result.repackaged, true);
  const npmCalls = f.calls.filter((c) => c.argv.join(" ").includes("npm run build:wasm"));
  assert.ok(npmCalls[npmCalls.length - 1].argv.includes("--no-opt"));
  assert.equal(verifyPackaged(f.root, missingDeps).ok, true);
});

test("optimizer version change invalidates via optimizer-identity only (TASK-706)", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps);
  const v134 = { state: "available", source: "path", mode: "optimized", version: "wasm-opt version 134", flags: [] };
  const deps134 = { ...f.deps, optimizer: { ...v134, identity: optimizerIdentityString(v134) } };
  const v = verifyPackaged(f.root, deps134);
  assert.equal(v.ok, false);
  assert.deepEqual(v.reasons, ["optimizer-identity"]);
  assert.equal(ensurePackaged(f.root, deps134).repackaged, true);
  assert.equal(verifyPackaged(f.root, deps134).ok, true);
});

test("profile flags change invalidates; equivalent reformat only trips manifests (TASK-706)", (t) => {
  const f = makeFixture(t);
  f.write("crates/editor-wasm/Cargo.toml", PROFILE_TOML);
  ensurePackaged(f.root, f.deps);
  assert.deepEqual(parsePackagingProfileFlags(f.root), PROFILE_FLAGS);
  // Same flags, multi-line array + comment: optimizer identity unchanged,
  // but the manifest bytes changed, so only `manifests` may reason.
  f.write(
    "crates/editor-wasm/Cargo.toml",
    '[package]\nname = "editor-wasm"\n\n[package.metadata.wasm-pack.profile.release]\n# canonical flags\nwasm-opt = [\n  "-Oz",\n  "--enable-bulk-memory",\n  "--enable-nontrapping-float-to-int",\n]\n',
  );
  assert.deepEqual(parsePackagingProfileFlags(f.root), PROFILE_FLAGS);
  const vFormat = verifyPackaged(f.root, f.deps);
  assert.ok(vFormat.reasons.includes("manifests"), `reasons=${vFormat.reasons}`);
  assert.ok(!vFormat.reasons.includes("optimizer-identity"), `reasons=${vFormat.reasons}`);
  // Real flag change: identity must reason (manifests too — same file).
  f.write(
    "crates/editor-wasm/Cargo.toml",
    '[package]\nname = "editor-wasm"\n\n[package.metadata.wasm-pack.profile.release]\nwasm-opt = ["-O2"]\n',
  );
  const vFlags = verifyPackaged(f.root, f.deps);
  assert.ok(vFlags.reasons.includes("optimizer-identity"), `reasons=${vFlags.reasons}`);
  assert.equal(ensurePackaged(f.root, f.deps).repackaged, true);
  assert.equal(verifyPackaged(f.root, f.deps).ok, true);
});

test("resolveOptimizerIdentity captures state, mode, version and flags (TASK-706)", (t) => {
  const f = makeFixture(t);
  f.write("crates/editor-wasm/Cargo.toml", PROFILE_TOML);
  const okRun = () => "wasm-opt version 133\n";
  const byPath = resolveOptimizerIdentity({ root: f.root, run: okRun, prefix: [], wasmOpt: { source: "path", binDir: null } });
  assert.equal(byPath.state, "available");
  assert.equal(byPath.mode, "optimized");
  assert.equal(byPath.optimal, true);
  assert.equal(byPath.version, "wasm-opt version 133");
  assert.deepEqual(byPath.flags, PROFILE_FLAGS);
  const missing = resolveOptimizerIdentity({ root: f.root, run: okRun, prefix: [], wasmOpt: { source: "missing", binDir: null } });
  assert.equal(missing.state, "missing");
  assert.equal(missing.mode, "no-opt");
  assert.equal(missing.optimal, false);
  assert.equal(missing.version, null);
  const toolchain = resolveOptimizerIdentity({
    root: f.root,
    run: (argv) => {
      assert.ok(argv[0].endsWith(join("bin", "wasm-opt")), `argv=${argv}`);
      return "wasm-opt version 133\n";
    },
    prefix: [],
    wasmOpt: { source: "toolchain", binDir: join(f.root, "bin") },
  });
  assert.equal(toolchain.source, "toolchain");
  assert.equal(toolchain.version, "wasm-opt version 133");
  assert.equal(toolchain.mode, "optimized");
  // Absent profile manifest: flags default to the recorded empty list.
  assert.deepEqual(parsePackagingProfileFlags(join(f.root, "absent")), []);
});

test("two canonical entries in a row package only once (TASK-716 spy)", (t) => {
  const f = makeFixture(t);
  ensurePackaged(f.root, f.deps); // just wasm-release
  ensurePackaged(f.root, f.deps); // npm run build (via ensure)
  assert.equal(f.npmRuns(), 1, "one wasm-pack packaging per release build");
  const cargoBuilds = f.calls.filter((c) => c.argv.join(" ").includes("cargo build")).length;
  assert.equal(cargoBuilds, 2, "cargo fingerprints are still checked on every entry");
});

test("just build and npm build share the single canonical entry (TASK-716)", () => {
  const repoRoot = join(dirname(fileURLToPath(import.meta.url)), "..", "..");
  const justfile = readFileSync(join(repoRoot, "justfile"), "utf8");
  const pkg = JSON.parse(readFileSync(join(repoRoot, "frontend", "package.json"), "utf8"));
  // npm build delegates to the oracle once; it never re-runs build:wasm itself.
  assert.match(pkg.scripts.build, /wasm-build\.mjs ensure/);
  assert.ok(!pkg.scripts.build.includes("build:wasm"), `npm build must wrap ensure only: ${pkg.scripts.build}`);
  // The isolated primitive keeps the equivalent release profile (pin + flags).
  assert.match(pkg.scripts["build:wasm"], /ASDF_BINARYEN_VERSION=133 wasm-pack build --target web --release --out-dir \.\.\/\.\.\/frontend\/src\/wasm/);
  // just build carries no wasm-release pre-pass...
  assert.ok(!/^build:.*wasm-release/m.test(justfile), "just build must not depend on wasm-release");
  // ...and wasm-release itself delegates to the same oracle, not raw wasm-pack.
  const wasmRelease = justfile.slice(justfile.indexOf("\nwasm-release:"), justfile.indexOf("\ninstall:"));
  assert.match(wasmRelease, /wasm-build\.mjs ensure/);
  assert.ok(!wasmRelease.includes("wasm-pack build"), "wasm-release must not invoke wasm-pack directly");
  // Dev access is preserved.
  assert.match(justfile, /wasm-pack build --target web --dev/);
});

test("manifest hash is stable and tolerates a missing .cargo/config.toml", (t) => {
  const f = makeFixture(t);
  const before = hashManifests(f.root);
  assert.equal(hashManifests(f.root), before);
  rmSync(join(f.root, ".cargo", "config.toml"));
  assert.notEqual(hashManifests(f.root), before);
});
