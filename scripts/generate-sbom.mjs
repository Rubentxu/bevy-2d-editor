#!/usr/bin/env node
// Generate a CycloneDX SBOM (JSON, spec 1.5) for a Bevy 2D Editor release.
//
// Sources (read-only; this script publishes and signs NOTHING):
//   - Rust: `cargo metadata --format-version 1` over the FULL workspace
//     graph (658 packages at v0.110.12: 9 workspace members + registry
//     deps), including each package's `resolve` dependency edges.
//   - npm: `frontend/package-lock.json` (lockfileVersion 3 `packages`).
//     npm edges are NOT emitted: the lockfile stores direct dependency
//     names, not resolved paths, so edges would be invented precision.
//     npm packages are listed as flat components instead.
//
// Determinism: components are sorted by bom-ref and dependency lists are
// sorted; the only run-varying fields are `metadata.timestamp` (and the
// output bytes that follow from it). `serialNumber` is derived from the
// source commit so re-runs on the same revision agree.
//
// Correspondence with a release tag is the CALLER's job (see
// docs/distribution-plan.md section 7): point --src at the tree whose
// lockfiles must be fingerprinted. For v0.110.12 the Cargo.lock package
// SET is unchanged since the tag but two workspace crates gained edges
// after it, so the SBOM is generated from a `git archive v0.110.12`
// extraction, never from an unverified current tree:
//
//   WORK="$(mktemp -d)"
//   git archive v0.110.12 | tar -x -C "$WORK"
//   node scripts/generate-sbom.mjs --src "$WORK" \
//     --commit "$(git rev-parse v0.110.12)" --tag v0.110.12 \
//     --out dist/bevy2d-editor-0.110.12-sbom.cyclonedx.json
//
// Generating from the current tree instead is equally explicit:
//   node scripts/generate-sbom.mjs            # --src defaults to repo root
//
// Options:
//   --src DIR       tree to fingerprint (default: repo root)
//   --out PATH      output file (default: <src>/dist/bevy2d-editor-<version>-sbom.cyclonedx.json;
//                   relative paths resolve against the current directory)
//   --commit SHA    source commit recorded in metadata (default: git HEAD of --src)
//   --tag vX.Y.Z    source tag recorded in metadata; version defaults to it
//   --version X.Y.Z product version recorded in metadata (default: tag or 0.0.0)

import { execFile } from "node:child_process";
import { createHash } from "node:crypto";
import { mkdir, readFile, writeFile } from "node:fs/promises";
import path from "node:path";
import process from "node:process";
import { fileURLToPath } from "node:url";
import { promisify } from "node:util";

const execFileAsync = promisify(execFile);
const TOOL_VERSION = "1.0.0";

function fail(message) {
  console.error(`sbom: ${message}`);
  process.exit(1);
}

function parseArgs(argv) {
  const opts = {};
  for (let i = 0; i < argv.length; i += 1) {
    const arg = argv[i];
    if (arg === "--help" || arg === "-h") {
      console.log(`Usage: node scripts/generate-sbom.mjs [options]\n\nReads cargo metadata + frontend/package-lock.json from --src and writes a CycloneDX 1.5 SBOM.\nSee the header comment of this file for options and the tag-correspondence procedure.`);
      process.exit(0);
    }
    const eq = arg.indexOf("=");
    const flag = eq > 0 ? arg.slice(0, eq) : arg;
    const inline = eq > 0 ? arg.slice(eq + 1) : undefined;
    if (!["--src", "--out", "--commit", "--tag", "--version"].includes(flag)) {
      fail(`unknown argument: ${arg}`);
    }
    const value = inline ?? argv[i + 1];
    if (value === undefined || value.startsWith("--")) fail(`${flag} needs a value`);
    if (inline === undefined) i += 1;
    opts[flag.slice(2)] = value;
  }
  return opts;
}

async function gitHead(dir) {
  try {
    const { stdout } = await execFileAsync("git", ["rev-parse", "HEAD"], { cwd: dir });
    return stdout.trim();
  } catch {
    return null;
  }
}

// `cargo metadata` modes, strictest first. --frozen asserts Cargo.lock is
// untouched and forbids network; the fallbacks exist for trees without a
// populated registry cache. The plain fallback may rewrite Cargo.lock in
// --src, so it is logged loudly when used.
async function cargoMetadata(src) {
  const modes = [
    ["--frozen", "--offline"],
    ["--offline"],
    [],
  ];
  let lastError;
  for (const extra of modes) {
    try {
      const { stdout } = await execFileAsync(
        "cargo",
        ["metadata", "--format-version", "1", ...extra],
        { cwd: src, maxBuffer: 128 * 1024 * 1024 },
      );
      if (extra.length === 0) {
        console.error("sbom: WARNING cargo metadata ran without --frozen/--offline; Cargo.lock in --src may have been rewritten");
      }
      return JSON.parse(stdout);
    } catch (error) {
      lastError = error;
    }
  }
  fail(`cargo metadata failed in ${src}: ${lastError?.stderr?.trim() || lastError?.message || lastError}`);
}

// Codepoint order, not localeCompare: reproducible across locales/tools.
function cmpStr(a, b) {
  return a < b ? -1 : a > b ? 1 : 0;
}

function shortHash(text) {
  return createHash("sha256").update(text).digest("hex").slice(0, 8);
}

function cargoBomRef(pkg, isWorkspaceMember) {
  if (pkg.source === null) return `path:${pkg.name}@${pkg.version}`;
  if (pkg.source.startsWith("registry+")) return `pkg:cargo/${pkg.name}@${pkg.version}`;
  // git and other exotic sources: keep the purl namespace out of it and
  // disambiguate equal name@version pairs by source digest.
  return `git:${shortHash(pkg.source)}:${pkg.name}@${pkg.version}`;
}

function cargoComponents(metadata) {
  const workspaceIds = new Set(metadata.workspace_members);
  const byMetadataId = new Map();
  const components = metadata.packages.map((pkg) => {
    const isWorkspaceMember = workspaceIds.has(pkg.id);
    const bomRef = cargoBomRef(pkg, isWorkspaceMember);
    byMetadataId.set(pkg.id, bomRef);
    // A purl asserts a registry identity; workspace/path crates have none
    // published (crates.io is blocked, distribution-plan section 5), so
    // only registry-sourced packages get one. Absent purl + explicit
    // source property beats a fabricated cargo purl.
    const purl = pkg.source?.startsWith("registry+")
      ? `pkg:cargo/${pkg.name}@${pkg.version}`
      : undefined;
    const hasBin = pkg.targets.some((t) => t.kind.includes("bin"));
    const sourceKind = isWorkspaceMember
      ? "workspace"
      : pkg.source === null
        ? "path"
        : pkg.source.startsWith("registry+")
          ? "crates.io"
          : pkg.source;
    const component = {
      "bom-ref": bomRef,
      type: hasBin ? "application" : "library",
      name: pkg.name,
      version: pkg.version,
    };
    if (purl !== undefined) component.purl = purl;
    if (pkg.license) component.licenses = [{ expression: pkg.license.trim() }];
    if (pkg.checksum) component.hashes = [{ alg: "SHA-256", content: pkg.checksum }];
    component.properties = [{ name: "bevy2d:source", value: sourceKind }];
    if (isWorkspaceMember) {
      component.properties.push({ name: "bevy2d:workspaceMember", value: "true" });
    }
    if (!pkg.license && pkg.license_file) {
      component.properties.push({ name: "bevy2d:licenseFile", value: pkg.license_file });
    }
    return component;
  });
  components.sort((a, b) => cmpStr(a["bom-ref"], b["bom-ref"]));
  return { components, byMetadataId };
}

function cargoDependencies(metadata, byMetadataId) {
  if (!metadata.resolve) fail("cargo metadata returned no resolve graph (unexpected without --no-deps)");
  const dependencies = [];
  for (const node of metadata.resolve.nodes) {
    const ref = byMetadataId.get(node.id);
    if (ref === undefined) continue;
    const dependsOn = node.deps
      .map((dep) => byMetadataId.get(dep.pkg))
      .filter((depRef) => depRef !== undefined)
      .sort();
    dependencies.push({ ref, dependsOn: [...new Set(dependsOn)].sort() });
  }
  dependencies.sort((a, b) => cmpStr(a.ref, b.ref));
  return dependencies;
}

function npmPurl(name, version) {
  // purl spec: scoped names encode the leading @ as %40, slash stays.
  const encoded = name.startsWith("@") ? `%40${name.slice(1)}` : name;
  return `pkg:npm/${encoded}@${version}`;
}

async function npmComponents(src) {
  const lockPath = path.join(src, "frontend", "package-lock.json");
  let lockText;
  try {
    lockText = await readFile(lockPath, "utf8");
  } catch {
    console.error(`sbom: no npm lockfile at ${lockPath}; emitting cargo components only`);
    return [];
  }
  const lock = JSON.parse(lockText);
  if (lock.lockfileVersion !== 3 || typeof lock.packages !== "object" || lock.packages === null) {
    fail(`${lockPath}: expected lockfileVersion 3 with a packages object`);
  }
  const seen = new Set();
  const components = [];
  for (const [entryPath, entry] of Object.entries(lock.packages)) {
    if (entryPath === "") continue; // root project entry
    if (!entry.version) continue; // link/workspace stubs carry no version
    const name = entry.name ?? entryPath.slice(entryPath.lastIndexOf("node_modules/") + "node_modules/".length);
    const purl = npmPurl(name, entry.version);
    if (seen.has(purl)) continue; // same name@version nested twice = one component
    seen.add(purl);
    const component = {
      "bom-ref": purl,
      type: "library",
      name,
      version: entry.version,
      purl,
    };
    if (typeof entry.license === "string") {
      component.licenses = [{ expression: entry.license.trim() }];
    }
    components.push(component);
  }
  components.sort((a, b) => cmpStr(a["bom-ref"], b["bom-ref"]));
  return components;
}

const opts = parseArgs(process.argv.slice(2));
const repoRoot = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const src = path.resolve(opts.src ?? repoRoot);
const version = opts.version ?? opts.tag?.replace(/^v/, "") ?? "0.0.0";
const outPath = opts.out
  ? path.resolve(opts.out)
  : path.join(src, "dist", `bevy2d-editor-${version}-sbom.cyclonedx.json`);

let commit = opts.commit ?? (await gitHead(src));
if (commit === null) {
  console.error(`sbom: WARNING no git HEAD under ${src}; recording commit=unknown`);
  commit = "unknown";
}

const metadata = await cargoMetadata(src);
const { components: cargo, byMetadataId } = cargoComponents(metadata);
const dependencies = cargoDependencies(metadata, byMetadataId);
const npm = await npmComponents(src);
const components = [...cargo, ...npm].sort((a, b) => cmpStr(a["bom-ref"], b["bom-ref"]));

const uuidHex = createHash("sha256").update(`${commit}:${version}:${opts.tag ?? ""}`).digest("hex").slice(0, 32);
const serialNumber = `urn:uuid:${uuidHex.slice(0, 8)}-${uuidHex.slice(8, 12)}-${uuidHex.slice(12, 16)}-${uuidHex.slice(16, 20)}-${uuidHex.slice(20, 32)}`;

const bomProperties = [
  { name: "bevy2d:sourceCommit", value: commit },
  { name: "bevy2d:generator", value: `scripts/generate-sbom.mjs@${TOOL_VERSION}` },
];
if (opts.tag) bomProperties.push({ name: "bevy2d:sourceTag", value: opts.tag });

const bom = {
  bomFormat: "CycloneDX",
  specVersion: "1.5",
  serialNumber,
  version: 1,
  metadata: {
    timestamp: new Date().toISOString(),
    tools: {
      components: [
        {
          type: "application",
          group: "bevy2d-editor",
          name: "generate-sbom.mjs",
          version: TOOL_VERSION,
        },
      ],
    },
    component: {
      "bom-ref": `bevy2d-editor@${version}`,
      type: "application",
      name: "bevy2d-editor",
      version,
      properties: [{ name: "bevy2d:sourceCommit", value: commit }],
    },
    properties: bomProperties,
  },
  components,
  dependencies,
};

const json = `${JSON.stringify(bom, null, 2)}\n`;
await mkdir(path.dirname(outPath), { recursive: true });
await writeFile(outPath, json, "utf8");
const digest = createHash("sha256").update(json).digest("hex");
console.log(`sbom: wrote ${outPath} (${Buffer.byteLength(json)} bytes, sha256 ${digest})`);
console.log(`sbom: cargo components=${cargo.length} npm components=${npm.length} total=${components.length} commit=${commit} version=${version}`);


