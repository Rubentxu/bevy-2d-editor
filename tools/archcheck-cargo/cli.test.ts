#!/usr/bin/env -S node --import tsx
/**
 * CLI fixture tests for the cargo-graph checker (TASK-7, AC1/AC3).
 *
 * check.test.ts exercises the pure rule engine in-process. This file
 * instead builds a minimal synthetic Cargo workspace in a temp dir
 * and runs the real CLI entry point (check.ts -> `cargo metadata`
 * -> parseCargoMetadata -> applyRules) against it. The forbidden
 * edge (editor-model -> editor-bevy, rule D2) exists ONLY under
 * `[target.'cfg(target_arch = "wasm32")'.dependencies]`, so a pass
 * proves the checker does not silently miss target-specific edges
 * that a plain `[dependencies]` scan would not see. A control
 * workspace without that edge must still pass with exit 0.
 *
 * Run with `npm test` inside tools/archcheck-cargo.
 */

import { spawnSync } from "node:child_process";
import { existsSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join } from "node:path";
import { fileURLToPath } from "node:url";

const toolDir = dirname(fileURLToPath(import.meta.url));
const checkTs = join(toolDir, "check.ts");

interface TestCase {
  name: string;
  pass: boolean;
  detail?: string;
}

const failed: TestCase[] = [];
const temps: string[] = [];

function expect(name: string, condition: boolean, detail?: string): void {
  if (condition) return;
  failed.push({ name, pass: false, detail });
}

function writeCrate(root: string, name: string, extraToml: string): void {
  const dir = join(root, "crates", name);
  mkdirSync(join(dir, "src"), { recursive: true });
  writeFileSync(
    join(dir, "Cargo.toml"),
    `[package]\nname = "${name}"\nversion = "0.1.0"\nedition = "2021"\n${extraToml}`,
  );
  writeFileSync(join(dir, "src", "lib.rs"), "// archcheck-cargo CLI fixture crate\n");
}

/** Builds a temp workspace; optionally with editor-model -> editor-bevy only under cfg(wasm32). */
function writeWorkspace(withTargetEdge: boolean): string {
  const root = mkdtempSync(join(tmpdir(), "archcheck-cargo-cli-"));
  temps.push(root);
  writeFileSync(
    join(root, "Cargo.toml"),
    `[workspace]\nmembers = ["crates/editor-model", "crates/editor-bevy"]\nresolver = "2"\n`,
  );
  const targetEdge = withTargetEdge
    ? `\n[target.'cfg(target_arch = "wasm32")'.dependencies]\neditor-bevy = { path = "../editor-bevy" }\n`
    : "";
  writeCrate(root, "editor-model", targetEdge);
  writeCrate(root, "editor-bevy", "");
  return root;
}

interface RunResult {
  status: number | null;
  stdout: string;
  stderr: string;
  error?: string;
}

function runChecker(workspaceRoot: string): RunResult {
  const tsxBin = join(toolDir, "node_modules", ".bin", "tsx");
  const useTsxBin = existsSync(tsxBin);
  const cmd = useTsxBin ? tsxBin : process.execPath;
  const args = useTsxBin ? [checkTs, workspaceRoot] : ["--import", "tsx", checkTs, workspaceRoot];
  const res = spawnSync(cmd, args, {
    cwd: toolDir,
    encoding: "utf8",
    timeout: 120_000,
  });
  return {
    status: res.status,
    stdout: res.stdout ?? "",
    stderr: res.stderr ?? "",
    error: res.error ? String(res.error) : undefined,
  };
}

try {
  // Forbidden edge present ONLY under cfg(target_arch = "wasm32"): D2 must fire.
  const bad = runChecker(writeWorkspace(true));
  expect(
    "CLI fixture: target-only editor-model -> editor-bevy (D2) exits 1",
    bad.status === 1,
    `status=${bad.status} error=${bad.error ?? ""} stderr=${bad.stderr.trim()}`,
  );
  expect(
    "CLI fixture: violation message cites rule D2 and the edge editor-model -> editor-bevy",
    bad.stderr.includes("[D2]") && bad.stderr.includes("editor-model -> editor-bevy"),
    `stderr=${bad.stderr.trim()}`,
  );

  // Control: identical workspace without the target dependency must pass.
  const good = runChecker(writeWorkspace(false));
  expect(
    "CLI fixture control: same workspace without the edge exits 0",
    good.status === 0,
    `status=${good.status} error=${good.error ?? ""} stderr=${good.stderr.trim()}`,
  );
  expect(
    "CLI fixture control: stdout reports all rules pass",
    good.stdout.includes("all 6 forbidden-edge rules pass"),
    `stdout=${good.stdout.trim()} stderr=${good.stderr.trim()}`,
  );
} finally {
  for (const root of temps) {
    rmSync(root, { recursive: true, force: true });
  }
}

// ── Report ────────────────────────────────────────────────────────────────

if (failed.length > 0) {
  process.stderr.write(`archcheck-cargo CLI fixture tests: ${failed.length} failure(s)\n`);
  for (const f of failed) {
    process.stderr.write(`- ${f.name}${f.detail ? `: ${f.detail}` : ""}\n`);
  }
  process.exit(1);
}
process.stdout.write("archcheck-cargo CLI fixture tests: all pass\n");
