// Tests for the Clippy no-new-debt ratchet (TASK-736).
// Run: node --test tools/archcheck/clippy-ratchet.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  BASELINE_REL,
  buildCommand,
  MODES,
  parseCargoJson,
  ratchet,
  validateBaseline,
} from "./clippy-ratchet.mjs";

const SCRIPT = fileURLToPath(new URL("./clippy-ratchet.mjs", import.meta.url));

function cargoMessage(level, code, file, line = 1) {
  return JSON.stringify({
    reason: "compiler-message",
    message: {
      level,
      code: code ? { code } : null,
      message: "synthetic",
      spans: [{ file_name: file, line_start: line, is_primary: true }],
    },
  });
}

test("TASK-736 clippy parseCargoJson counts only clippy:: diagnostics per file/lint and normalizes root", () => {
  const root = "/repo";
  const raw = [
    cargoMessage("warning", "clippy::collapsible_if", "/repo/crates/a/src/lib.rs"),
    cargoMessage("warning", "clippy::collapsible_if", "/repo/crates/a/src/lib.rs", 2),
    cargoMessage("warning", "clippy::too_many_arguments", "/repo/crates/a/src/lib.rs"),
    cargoMessage("error", "clippy::never_loop", "/repo/crates/b/src/lib.rs"),
    cargoMessage("warning", "unused_imports", "/repo/crates/a/src/lib.rs"),
    JSON.stringify({ reason: "compiler-artifact" }),
    "cargo non-json noise",
  ].join("\n");
  const parsed = parseCargoJson(raw, root);
  assert.equal(parsed.total, 4, "rustc warnings and non-clippy messages are excluded");
  assert.deepEqual(Object.fromEntries(parsed.counts), {
    "crates/a/src/lib.rs|clippy::collapsible_if": 2,
    "crates/a/src/lib.rs|clippy::too_many_arguments": 1,
    "crates/b/src/lib.rs|clippy::never_loop": 1,
  });
});

test("TASK-736 clippy ratchet: equal/lower passes, new pair or count growth fails, orphans reported", () => {
  const entries = [
    { mode: "native", file: "crates/a/src/lib.rs", lint: "clippy::collapsible_if", max: 2, owner: "quality", reason: "baseline" },
    { mode: "native", file: "crates/a/src/lib.rs", lint: "clippy::too_many_arguments", max: 1, owner: "quality", reason: "baseline" },
    { mode: "wasm", file: "crates/a/src/lib.rs", lint: "clippy::collapsible_if", max: 9, owner: "quality", reason: "baseline" },
  ];
  const ok = ratchet(
    "native",
    new Map([
      ["crates/a/src/lib.rs|clippy::collapsible_if", 2],
      ["crates/a/src/lib.rs|clippy::too_many_arguments", 1],
    ]),
    entries,
  );
  assert.equal(ok.status, "ok");
  assert.equal(ok.known.length, 2);
  assert.equal(ok.orphans.length, 0, "other modes do not leak into this mode's ratchet");

  const grew = ratchet("native", new Map([["crates/a/src/lib.rs|clippy::collapsible_if", 3]]), entries);
  assert.equal(grew.status, "violation");
  assert.equal(grew.increased.length, 1);
  assert.equal(grew.orphans.length, 1, "absent baseline pair is reported as orphan/shrink");

  const fresh = ratchet("native", new Map([["crates/b/src/lib.rs|clippy::never_loop", 1]]), entries);
  assert.equal(fresh.status, "violation");
  assert.equal(fresh.newPairs.length, 1);
});

test("TASK-736 clippy baseline entries require owner/reason (no TODO), positive max and known mode/clippy lint", () => {
  const good = { mode: "native", file: "crates/a/src/lib.rs", lint: "clippy::collapsible_if", max: 1, owner: "quality", reason: "legacy" };
  assert.deepEqual(validateBaseline({ schema_version: 1, entries: [good] }), []);
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, owner: "" }] }).some((p) => p.includes("owner")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, reason: "TODO" }] }).some((p) => p.includes("TODO")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, max: 0 }] }).some((p) => p.includes("max")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, mode: "magic" }] }).some((p) => p.includes("mode")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, lint: "unused_imports" }] }).some((p) => p.includes("clippy::")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [good, { ...good }] }).some((p) => p.includes("duplicate")));
});

test("TASK-736 clippy modes cover native, wasm32 and no-bevy feature profiles with cap-lints warn", () => {
  assert.deepEqual(Object.keys(MODES), ["native", "wasm", "no-bevy"]);
  for (const mode of Object.keys(MODES)) {
    const cmd = buildCommand(mode);
    assert.equal(cmd.bin, "bld");
    assert.ok(cmd.args.includes("--locked"), mode);
    assert.ok(cmd.args.includes("--message-format=json"), mode);
    const tail = cmd.args.slice(cmd.args.indexOf("--") + 1).join(" ");
    assert.equal(tail, "--cap-lints warn", mode);
  }
  assert.ok(buildCommand("wasm").args.includes("wasm32-unknown-unknown"));
  assert.ok(buildCommand("no-bevy").args.includes("--no-default-features"));
  assert.equal(buildCommand("unknown"), null);
});

function fixtureRoot(t, entries) {
  const root = mkdtempSync(join(tmpdir(), "clippy-ratchet-cli-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "tools/archcheck"), { recursive: true });
  writeFileSync(
    join(root, BASELINE_REL),
    JSON.stringify({ schema_version: 1, task: "TASK-736", method: "fixture", entries }),
  );
  return root;
}

test("TASK-736 clippy CLI passes on baselined counts and exits 1 on new debt or invalid baseline", (t) => {
  const root = fixtureRoot(t, [
    { mode: "native", file: "crates/a/src/lib.rs", lint: "clippy::collapsible_if", max: 1, owner: "quality", reason: "legacy" },
  ]);
  const same = join(root, "same.jsonl");
  writeFileSync(same, cargoMessage("warning", "clippy::collapsible_if", join(root, "crates/a/src/lib.rs")) + "\n");
  let res = spawnSync(process.execPath, [SCRIPT, "--mode", "native", "--root", root, "--input", same], { encoding: "utf8" });
  assert.equal(res.status, 0, res.stdout + res.stderr);
  assert.match(res.stdout, /OK \(no new Clippy debt\)/);

  const more = join(root, "more.jsonl");
  writeFileSync(
    more,
    [1, 2]
      .map(() => cargoMessage("warning", "clippy::collapsible_if", join(root, "crates/a/src/lib.rs")))
      .join("\n"),
  );
  res = spawnSync(process.execPath, [SCRIPT, "--mode", "native", "--root", root, "--input", more], { encoding: "utf8" });
  assert.equal(res.status, 1);
  assert.match(res.stdout, /INCREASED crates\/a\/src\/lib\.rs\|clippy::collapsible_if/);

  const badRoot = fixtureRoot(t, [
    { mode: "native", file: "crates/a/src/lib.rs", lint: "clippy::collapsible_if", max: 1, owner: "", reason: "legacy" },
  ]);
  const okFile = join(badRoot, "ok.jsonl");
  writeFileSync(okFile, cargoMessage("warning", "clippy::collapsible_if", join(badRoot, "crates/a/src/lib.rs")) + "\n");
  res = spawnSync(process.execPath, [SCRIPT, "--mode", "native", "--root", badRoot, "--input", okFile], { encoding: "utf8" });
  assert.equal(res.status, 1, "invalid baseline must fail even when counts match");
  assert.match(res.stdout, /BASELINE PROBLEM/);
});
