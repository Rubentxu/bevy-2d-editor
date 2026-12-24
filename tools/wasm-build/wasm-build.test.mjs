// Tests for the WASM packaging oracle (TASK-243). Everything runs against a
// temporary fixture workspace with a fake command runner: no cargo, no npm,
// no network. Run: node --test tools/wasm-build/wasm-build.test.mjs
import assert from "node:assert/strict";
import { mkdtempSync, mkdirSync, readFileSync, rmSync, writeFileSync, existsSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { ensurePackaged, findWasmOptBinDir, hashManifests, resolveWasmOpt, verifyPackaged } from "./wasm-build.mjs";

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

test("manifest hash is stable and tolerates a missing .cargo/config.toml", (t) => {
  const f = makeFixture(t);
  const before = hashManifests(f.root);
  assert.equal(hashManifests(f.root), before);
  rmSync(join(f.root, ".cargo", "config.toml"));
  assert.notEqual(hashManifests(f.root), before);
});
