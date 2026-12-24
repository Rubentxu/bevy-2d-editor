// WASM packaging oracle extracted from the inline pipeline shell (TASK-188, TASK-243).
// Cargo fingerprints decide rebuilds for the whole wasm graph; this tool only
// decides whether the already-packaged files still verify against the cargo
// artifact that was just built, and repackages (npm run build:wasm) when not.
// TASK-306: the packaged artifact is the release profile (cargo --release,
// wasm-pack --release with wasm-opt -Oz from crates/editor-wasm metadata),
// so the served/CI bytes match the production budget instead of --dev.
// Stamp format is byte-compatible with the former shell stamp (10 lines):
//   cargo wasm hash, wasm-pack version, rustc version, frontend package.json
//   hash, manifests hash, then packaged signatures (bg.wasm, js, d.ts,
//   bg.wasm.d.ts, wasm package.json). Existing stamps stay valid.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, readFileSync, readdirSync, rmSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { delimiter, join, resolve } from "node:path";
import { pathToFileURL } from "node:url";

export const STAMP_FIELDS = [
  "cargo-artifact",
  "wasm-pack-version",
  "rustc-version",
  "frontend-package-json",
  "manifests",
  "packaged-bg-wasm",
  "packaged-js",
  "packaged-d-ts",
  "packaged-bg-wasm-d-ts",
  "packaged-pkg-json",
];

export function sha256Bytes(bytes) {
  return createHash("sha256").update(bytes).digest("hex");
}

export function sha256File(path) {
  if (!existsSync(path)) return null;
  return sha256Bytes(readFileSync(path));
}

// Manifests hash, byte-compatible with the former shell pipeline:
//   { sha256sum ../Cargo.toml ../.cargo/config.toml ../crates/*/Cargo.toml; } | sha256sum
// i.e. sha256 over "<hash>  <path>\n" lines in that exact order, glob sorted.
// Missing files are skipped, exactly as sha256sum behaved in the shell.
export function hashManifests(root) {
  const cratesDir = join(root, "crates");
  const crateManifests = existsSync(cratesDir)
    ? readdirSync(cratesDir, { withFileTypes: true })
        .filter((e) => e.isDirectory() && existsSync(join(cratesDir, e.name, "Cargo.toml")))
        .map((e) => `crates/${e.name}/Cargo.toml`)
        .sort()
    : [];
  const relPaths = ["Cargo.toml", ".cargo/config.toml", ...crateManifests];
  let lines = "";
  for (const rel of relPaths) {
    const hash = sha256File(join(root, rel));
    if (hash !== null) lines += `${hash}  ../${rel}\n`;
  }
  return sha256Bytes(Buffer.from(lines, "utf8"));
}

// Packaged .d.ts signatures ignore whitespace (shell: tr -d ' \t\r\n'), so a
// prettier reformat of the generated declarations never forces a repackage.
export function sha256FileStripped(path) {
  if (!existsSync(path)) return null;
  const kept = [...readFileSync(path)].filter((b) => b !== 0x20 && b !== 0x09 && b !== 0x0d && b !== 0x0a);
  return sha256Bytes(Buffer.from(kept));
}

export function packagedSignatures(wasmDir) {
  return {
    wsign: sha256File(join(wasmDir, "editor_application_bg.wasm")),
    jsign: sha256File(join(wasmDir, "editor_application.js")),
    dsign: sha256FileStripped(join(wasmDir, "editor_application.d.ts")),
    bsign: sha256FileStripped(join(wasmDir, "editor_application_bg.wasm.d.ts")),
    psign: sha256File(join(wasmDir, "package.json")),
  };
}

export function computeStamp({ artifactHash, wasmPackVersion, rustcVersion, frontendPkgHash, manifestHash, sigs }) {
  const fields = [
    artifactHash ?? "",
    wasmPackVersion ?? "",
    rustcVersion ?? "",
    frontendPkgHash ?? "",
    manifestHash ?? "",
    sigs.wsign ?? "",
    sigs.jsign ?? "",
    sigs.dsign ?? "",
    sigs.bsign ?? "",
    sigs.psign ?? "",
  ];
  return fields.join("\n") + "\n";
}

export function parseStamp(text) {
  if (text === null || text === undefined) return null;
  const lines = text.replace(/\n+$/, "").split("\n");
  return lines.length === STAMP_FIELDS.length ? lines : null;
}

// Compare a stored stamp against freshly computed values, field by field.
// Returns the names of mismatching fields (empty array means verified fresh).
export function diffStamp(storedText, fresh) {
  const stored = parseStamp(storedText);
  if (stored === null) return ["stamp-missing-or-malformed"];
  const freshLines = [];
  freshLines.push(fresh.artifactHash ?? "");
  freshLines.push(fresh.wasmPackVersion ?? "");
  freshLines.push(fresh.rustcVersion ?? "");
  freshLines.push(fresh.frontendPkgHash ?? "");
  freshLines.push(fresh.manifestHash ?? "");
  freshLines.push(fresh.sigs.wsign ?? "");
  freshLines.push(fresh.sigs.jsign ?? "");
  freshLines.push(fresh.sigs.dsign ?? "");
  freshLines.push(fresh.sigs.bsign ?? "");
  freshLines.push(fresh.sigs.psign ?? "");
  const reasons = [];
  for (let i = 0; i < STAMP_FIELDS.length; i++) {
    if (stored[i] !== freshLines[i]) reasons.push(STAMP_FIELDS[i]);
  }
  return reasons;
}

export function defaultRunner(argv, { cwd, env } = {}) {
  return execFileSync(argv[0], argv.slice(1), {
    cwd,
    env,
    encoding: "utf8",
    stdio: ["ignore", "pipe", "inherit"],
  });
}

export function bldPrefix() {
  return spawnSync("/bin/sh", ["-c", "command -v bld"], { encoding: "utf8" }).status === 0 ? ["bld", "rust"] : [];
}

// wasm-opt (binaryen) resolution for the release profile (TASK-306).
// The canonical opt flag is `wasm-opt = ["-Oz"]` in
// crates/editor-wasm/Cargo.toml; wasm-pack shells out to a host
// `wasm-opt`. This host has binaryen installed via asdf but the
// project .tool-versions does not pin it, so the shim exits 126.
// Order: (1) working `wasm-opt` on PATH, (2) newest asdf toolchain
// install (its bin dir is prepended to the child PATH), (3) missing:
// the caller falls back to `--no-opt` so the build never breaks and
// the skipped optimisation is reported, never simulated.
export function findWasmOptBinDir(binaryenInstallsDir) {
  if (!existsSync(binaryenInstallsDir)) return null;
  const versions = readdirSync(binaryenInstallsDir, { withFileTypes: true })
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort((a, b) => {
      const na = Number.parseInt(a, 10);
      const nb = Number.parseInt(b, 10);
      if (Number.isFinite(na) && Number.isFinite(nb) && na !== nb) return nb - na;
      return b.localeCompare(a);
    });
  for (const version of versions) {
    const binDir = join(binaryenInstallsDir, version, "bin");
    if (existsSync(join(binDir, "wasm-opt"))) return binDir;
  }
  return null;
}

export function defaultBinaryenInstallsDir(env = process.env) {
  const dataDir = env.ASDF_DATA_DIR || join(homedir(), ".asdf");
  return join(dataDir, "installs", "binaryen");
}

export function resolveWasmOpt({ run, prefix, env = process.env, binaryenInstallsDir } = {}) {
  const runner = run ?? defaultRunner;
  const pfx = prefix ?? bldPrefix();
  try {
    runner([...pfx, "wasm-opt", "--version"], {});
    return { source: "path", binDir: null };
  } catch {
    // No working wasm-opt on PATH; try the asdf toolchain installs.
  }
  const binDir = findWasmOptBinDir(binaryenInstallsDir ?? defaultBinaryenInstallsDir(env));
  if (binDir) return { source: "toolchain", binDir };
  return { source: "missing", binDir: null };
}

export function resolveRoot(option, cwd = process.cwd()) {
  if (option) return resolve(option);
  if (process.env.WASM_BUILD_ROOT) return resolve(process.env.WASM_BUILD_ROOT);
  if (existsSync(join(cwd, "Cargo.toml"))) return resolve(cwd);
  return resolve(cwd, "..");
}

// Locate the raw cargo wasm artifact through cargo metadata, so the real
// worker environment (CARGO_TARGET_DIR, .cargo/config) is honoured.
export function locateRawArtifact(root, run, prefix) {
  const out = run([...prefix, "cargo", "metadata", "--format-version", "1", "--no-deps"], { cwd: root });
  const meta = JSON.parse(out);
  return join(meta.target_directory, "wasm32-unknown-unknown", "release", "editor_application.wasm");
}

function collectInputs(root, rawArtifact, run, prefix, versions) {
  return {
    artifactHash: sha256File(rawArtifact),
    wasmPackVersion: versions?.wasmPack ?? run([...prefix, "wasm-pack", "--version"], { cwd: root }).trim(),
    rustcVersion: versions?.rustc ?? run(["rustc", "--version"], { cwd: root }).trim(),
    frontendPkgHash: sha256File(join(root, "frontend", "package.json")),
    manifestHash: hashManifests(root),
    sigs: packagedSignatures(join(root, "frontend", "src", "wasm")),
  };
}

// Read-only freshness check: exit-code grade verdict without building.
// Fails (non-empty reasons) on a stale packaged artifact, a changed relevant
// input (manifests, package.json, toolchain) or a missing/malformed stamp.
export function verifyPackaged(root, deps = {}) {
  const run = deps.run ?? defaultRunner;
  const prefix = deps.prefix ?? bldPrefix();
  const rawArtifact = deps.rawArtifact ?? locateRawArtifact(root, run, prefix);
  const fresh = collectInputs(root, rawArtifact, run, prefix, deps.versions);
  const stampPath = join(root, "frontend", "src", "wasm", ".pipeline-stamp");
  const stored = existsSync(stampPath) ? readFileSync(stampPath, "utf8") : null;
  const reasons = diffStamp(stored, fresh);
  if (fresh.artifactHash === null && !reasons.includes("cargo-artifact")) reasons.push("cargo-artifact-missing");
  return { ok: reasons.length === 0, reasons, fresh };
}

// Full stage behaviour of the former inline shell:
// always run cargo build --release (Cargo fingerprints decide rebuilds), then
// repackage with wasm-pack only when the packaged bytes do not verify against it.
export function ensurePackaged(root, deps = {}) {
  const run = deps.run ?? defaultRunner;
  const prefix = deps.prefix ?? bldPrefix();
  const log = deps.log ?? console.log;
  const rawArtifact = deps.rawArtifact ?? locateRawArtifact(root, run, prefix);
  const before = sha256File(rawArtifact);
  run([...prefix, "cargo", "build", "-p", "editor-wasm", "--target", "wasm32-unknown-unknown", "--release", "--locked"], { cwd: root });
  const after = sha256File(rawArtifact);
  if (after === null) throw new Error(`cargo build produced no artifact at ${rawArtifact}`);
  const rebuiltCargo = before !== after;
  if (rebuiltCargo) log(`cargo rebuilt editor_application.wasm: ${before} -> ${after}`);
  else log("cargo fresh: editor_application.wasm unchanged");

  const frontendDir = join(root, "frontend");
  const wasmDir = join(frontendDir, "src", "wasm");
  const stampPath = join(wasmDir, ".pipeline-stamp");
  let fresh = collectInputs(root, rawArtifact, run, prefix, deps.versions);
  const stored = existsSync(stampPath) ? readFileSync(stampPath, "utf8") : null;
  if (diffStamp(stored, fresh).length === 0) {
    log("packaged wasm verified against the cargo artifact, skipping build:wasm");
    return { rebuiltCargo, repackaged: false, wasmOpt: null };
  }
  log("packaging inputs changed, rebuilding wasm package (release, wasm-opt -Oz when available)");
  const wasmOpt = deps.wasmOpt ?? resolveWasmOpt({ run, prefix });
  const npmArgv = [...prefix, "npm", "run", "build:wasm"];
  let childEnv;
  if (wasmOpt.source === "missing") {
    log(
      "WARNING: wasm-opt not found on PATH or in the asdf binaryen toolchain; packaging release WITHOUT optimisation (--no-opt). -Oz is NOT_RUN until a wasm-opt binary resolves.",
    );
    npmArgv.push("--", "--no-opt");
  } else if (wasmOpt.binDir) {
    log(`using toolchain wasm-opt from ${wasmOpt.binDir}`);
    childEnv = { ...process.env, PATH: `${wasmOpt.binDir}${delimiter}${process.env.PATH ?? ""}` };
  } else {
    log("using wasm-opt from PATH");
  }
  run(npmArgv, { cwd: frontendDir, env: childEnv });
  fresh = collectInputs(root, rawArtifact, run, prefix, deps.versions);
  writeFileSync(stampPath, computeStamp(fresh));
  rmSync(join(wasmDir, ".pipeline-key"), { force: true });
  return { rebuiltCargo, repackaged: true, wasmOpt };
}

function main(argv) {
  const command = argv[2] ?? "ensure";
  const rootOption = argv.find((a) => a.startsWith("--root="))?.slice("--root=".length);
  const root = resolveRoot(rootOption);
  if (command === "ensure") {
    ensurePackaged(root);
  } else if (command === "verify") {
    const { ok, reasons } = verifyPackaged(root);
    if (!ok) {
      console.error(`packaged wasm is stale or unverifiable: ${reasons.join(", ")}`);
      process.exit(1);
    }
    console.log("packaged wasm verified against the cargo artifact");
  } else if (command === "stamp") {
    const run = defaultRunner;
    const prefix = bldPrefix();
    const rawArtifact = locateRawArtifact(root, run, prefix);
    process.stdout.write(computeStamp(collectInputs(root, rawArtifact, run, prefix)));
  } else {
    console.error(`unknown command: ${command} (expected ensure|verify|stamp)`);
    process.exit(2);
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main(process.argv);
}

