// Tests for the ESLint no-new-debt ratchet (TASK-736).
// Run: node --test tools/archcheck/eslint-ratchet.test.mjs
import assert from "node:assert/strict";
import { spawnSync } from "node:child_process";
import { mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import {
  BASELINE_REL,
  gatherDebt,
  parseEslintJson,
  ratchet,
  RATCHET_RULES,
  scanInlineDisables,
  validateBaseline,
} from "./eslint-ratchet.mjs";

const SCRIPT = fileURLToPath(new URL("./eslint-ratchet.mjs", import.meta.url));

function eslintResult(filePath, messages) {
  return { filePath, messages };
}

test("TASK-736 eslint parseEslintJson counts messages per repo-relative file/rule and classifies fatal parse errors", () => {
  const root = "/repo";
  const raw = [
    eslintResult("/repo/frontend/src/a.ts", [
      { ruleId: "@typescript-eslint/no-explicit-any", severity: 2 },
      { ruleId: "@typescript-eslint/no-explicit-any", severity: 2 },
      { ruleId: "prefer-const", severity: 2 },
    ]),
    eslintResult("/repo/frontend/src/b.tsx", [{ ruleId: null, severity: 2, fatal: true }]),
  ];
  const parsed = parseEslintJson(raw, root);
  assert.equal(parsed.total, 4);
  assert.deepEqual(Object.fromEntries(parsed.counts), {
    "frontend/src/a.ts|@typescript-eslint/no-explicit-any": 2,
    "frontend/src/a.ts|prefer-const": 1,
    "frontend/src/b.tsx|<fatal>": 1,
  });
});

test("TASK-736 inline eslint-disable directives for ratchet rules are counted (no indiscriminate any)", (t) => {
  const root = mkdtempSync(join(tmpdir(), "eslint-ratchet-disables-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "frontend/src"), { recursive: true });
  writeFileSync(
    join(root, "frontend/src/a.ts"),
    "// eslint-disable-next-line @typescript-eslint/no-explicit-any\n" +
      "const x = 1 as any;\n" +
      "// eslint-disable-next-line no-console\n" +
      "console.log(x);\n" +
      "/* eslint-disable react-hooks/exhaustive-deps, @typescript-eslint/no-unused-vars */\n" +
      "const y = x;\n" +
      "// eslint-disable-next-line\n" +
      "const z = y;\n",
  );
  writeFileSync(join(root, "frontend/src/b.tsx"), "export const B = () => null;\n");
  const disables = scanInlineDisables(root);
  const counts = Object.fromEntries(disables.counts);
  assert.equal(counts["frontend/src/a.ts|disable:@typescript-eslint/no-explicit-any"], 2, "named + blanket disable count");
  assert.equal(counts["frontend/src/a.ts|disable:react-hooks/exhaustive-deps"], 2, "block + blanket disable count");
  assert.equal(counts["frontend/src/a.ts|disable:@typescript-eslint/no-unused-vars"], 2);
  assert.equal(counts["frontend/src/a.ts|disable:react/no-unescaped-entities"], 1, "blanket directive counts against every ratchet rule");
  assert.equal(disables.total, 7, "no-console disable is not a ratchet-rule suppression");
  assert.equal(Object.keys(counts).some((k) => k.includes("no-console")), false);
});

test("TASK-736 gatherDebt merges eslint messages and inline disables into one file/rule count", (t) => {
  const root = mkdtempSync(join(tmpdir(), "eslint-ratchet-gather-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "frontend/src"), { recursive: true });
  writeFileSync(join(root, "frontend/src/a.ts"), "// eslint-disable-next-line @typescript-eslint/no-explicit-any\nconst x = 1;\n");
  const debt = gatherDebt(
    [eslintResult(join(root, "frontend/src/a.ts"), [{ ruleId: "@typescript-eslint/no-explicit-any", severity: 2 }])],
    root,
  );
  assert.equal(debt.lintTotal, 1);
  assert.equal(debt.disableTotal, 1);
  assert.equal(debt.counts.get("frontend/src/a.ts|@typescript-eslint/no-explicit-any"), 1);
  assert.equal(debt.counts.get("frontend/src/a.ts|disable:@typescript-eslint/no-explicit-any"), 1);
});

test("TASK-753 generated frontend/src/wasm/ output is ignored by the ratchet (disables and eslint results)", (t) => {
  const root = mkdtempSync(join(tmpdir(), "eslint-ratchet-wasm-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "frontend/src/wasm"), { recursive: true });
  writeFileSync(
    join(root, "frontend/src/wasm/foo.d.ts"),
    "/* eslint-disable */\nexport type Foo = any;\n",
  );
  writeFileSync(
    join(root, "frontend/src/a.ts"),
    "// eslint-disable-next-line @typescript-eslint/no-explicit-any\nconst x = 1;\n",
  );

  const disables = scanInlineDisables(root);
  const counts = Object.fromEntries(disables.counts);
  assert.equal(disables.total, 1, "only authored source disable counts");
  assert.equal(counts["frontend/src/a.ts|disable:@typescript-eslint/no-explicit-any"], 1);
  assert.equal(
    Object.keys(counts).some((k) => k.startsWith("frontend/src/wasm/")),
    false,
    "generated wasm disables must not appear",
  );

  const debt = gatherDebt(
    [
      eslintResult(join(root, "frontend/src/wasm/foo.d.ts"), [
        { ruleId: "@typescript-eslint/no-explicit-any", severity: 2 },
      ]),
      eslintResult(join(root, "frontend/src/a.ts"), [
        { ruleId: "@typescript-eslint/no-explicit-any", severity: 2 },
      ]),
    ],
    root,
  );
  assert.equal(debt.lintTotal, 1, "eslint messages under generated wasm are filtered");
  assert.equal(debt.disableTotal, 1);
  assert.equal(
    [...debt.counts.keys()].some((k) => k.startsWith("frontend/src/wasm/")),
    false,
    "no debt keys for generated wasm output",
  );
  assert.equal(debt.counts.get("frontend/src/a.ts|@typescript-eslint/no-explicit-any"), 1);
  assert.equal(debt.counts.get("frontend/src/a.ts|disable:@typescript-eslint/no-explicit-any"), 1);

  const parsed = parseEslintJson(
    [eslintResult(join(root, "frontend/src/wasm/foo.d.ts"), [{ ruleId: "prefer-const", severity: 2 }])],
    root,
  );
  assert.equal(parsed.total, 0);
  assert.equal(parsed.counts.size, 0);
});

test("TASK-736 eslint ratchet: new pair/increase fail; equal or shrink passes; other eslint rules can be baselined", () => {
  const entries = [
    { file: "frontend/src/a.ts", rule: "@typescript-eslint/no-explicit-any", max: 2, owner: "quality", reason: "legacy" },
    { file: "frontend/src/a.ts", rule: "prefer-const", max: 1, owner: "quality", reason: "legacy" },
  ];
  const ok = ratchet(
    new Map([
      ["frontend/src/a.ts|@typescript-eslint/no-explicit-any", 2],
      ["frontend/src/a.ts|prefer-const", 1],
    ]),
    entries,
  );
  assert.equal(ok.status, "ok");
  assert.equal(ok.known.length, 2);

  const grew = ratchet(new Map([["frontend/src/a.ts|@typescript-eslint/no-explicit-any", 3]]), entries);
  assert.equal(grew.status, "violation");
  assert.equal(grew.increased.length, 1);
  assert.equal(grew.orphans.length, 1);

  const fresh = ratchet(new Map([["frontend/src/b.tsx|@typescript-eslint/no-explicit-any", 1]]), entries);
  assert.equal(fresh.status, "violation");
  assert.equal(fresh.newPairs.length, 1);
});

test("TASK-736 eslint baseline validation rejects TODO/empty owner/reason, <fatal>, bad max, duplicates and non-ratchet disable", () => {
  const good = { file: "frontend/src/a.ts", rule: RATCHET_RULES[0], max: 1, owner: "quality", reason: "legacy" };
  assert.deepEqual(validateBaseline({ schema_version: 1, entries: [good] }), []);
  assert.deepEqual(validateBaseline({ schema_version: 1, entries: [{ ...good, rule: "prefer-const" }] }), [], "other active eslint rules may be baselined");
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, owner: "" }] }).some((p) => p.includes("owner")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, reason: "TODO" }] }).some((p) => p.includes("TODO")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, rule: "<fatal>" }] }).some((p) => p.includes("<fatal>")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, rule: "disable:no-console" }] }).some((p) => p.includes("disable:")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [{ ...good, max: 0 }] }).some((p) => p.includes("max")));
  assert.ok(validateBaseline({ schema_version: 1, entries: [good, { ...good }] }).some((p) => p.includes("duplicate")));
});

function fixtureRoot(t, entries) {
  const root = mkdtempSync(join(tmpdir(), "eslint-ratchet-cli-"));
  t.after(() => rmSync(root, { recursive: true, force: true }));
  mkdirSync(join(root, "frontend/src"), { recursive: true });
  mkdirSync(join(root, "tools/archcheck"), { recursive: true });
  writeFileSync(join(root, "Cargo.toml"), "[workspace]\n");
  writeFileSync(join(root, "frontend/package.json"), "{}\n");
  writeFileSync(join(root, "frontend/src/a.ts"), "export const a = 1;\n");
  writeFileSync(
    join(root, BASELINE_REL),
    JSON.stringify({ schema_version: 1, task: "TASK-736", method: "fixture", entries }),
  );
  return root;
}

test("TASK-736 eslint CLI passes on baselined counts and exits 1 on new debt or bad baseline", (t) => {
  const entry = { file: "frontend/src/a.ts", rule: "@typescript-eslint/no-explicit-any", max: 1, owner: "quality", reason: "legacy" };
  const root = fixtureRoot(t, [entry]);
  const input = join(root, "eslint.json");
  writeFileSync(input, JSON.stringify([eslintResult(join(root, "frontend/src/a.ts"), [{ ruleId: entry.rule, severity: 2 }])]));
  let res = spawnSync(process.execPath, [SCRIPT, "--root", root, "--input", input], { encoding: "utf8" });
  assert.equal(res.status, 0, res.stdout + res.stderr);
  assert.match(res.stdout, /OK \(no new TS lint debt\)/);

  writeFileSync(input, JSON.stringify([eslintResult(join(root, "frontend/src/a.ts"), [{ ruleId: entry.rule, severity: 2 }, { ruleId: entry.rule, severity: 2 }])]));
  res = spawnSync(process.execPath, [SCRIPT, "--root", root, "--input", input], { encoding: "utf8" });
  assert.equal(res.status, 1);
  assert.match(res.stdout, /INCREASED frontend\/src\/a\.ts\|@typescript-eslint\/no-explicit-any/);

  const badRoot = fixtureRoot(t, [{ ...entry, owner: "" }]);
  const badInput = join(badRoot, "eslint.json");
  writeFileSync(badInput, JSON.stringify([eslintResult(join(badRoot, "frontend/src/a.ts"), [{ ruleId: entry.rule, severity: 2 }])]));
  res = spawnSync(process.execPath, [SCRIPT, "--root", badRoot, "--input", badInput], { encoding: "utf8" });
  assert.equal(res.status, 1);
  assert.match(res.stdout, /BASELINE PROBLEM/);
});
