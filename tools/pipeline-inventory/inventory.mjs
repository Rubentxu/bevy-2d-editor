// Suite inventory (TASK-244, R11): every test suite in the repo must be
// executed by a PipelineK gate or carry an explicit, visible exclusion.
// Superset of orphans.mjs (which stays as the Playwright-spec check):
//   - Playwright specs   frontend/tests/**/*.spec.ts
//   - Rust test targets  crates/*/tests/*.rs (+ crates with #[test] in src/)
//   - Tool test suites   tools/**/*.test.{ts,mjs}
//   - Playwright configs frontend/playwright*.config.ts (+ tests/*.playwright.config.ts)
// Coverage sources: explicit args in a pipeline step, or the workspace
// all-targets cargo step (full.pipeline.kts `rust-workspace`), or an
// explicit `-p <crate> --test <name>` / `npm test` in the tool's dir.
// Exit 1 on unexpected orphans. Known exclusions stay visible, never silent.
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, relative, sep } from "node:path";
import { fileURLToPath } from "node:url";

export const KNOWN_EXCLUDED = {
  // TASK-126: product bug (refreshGraph with no graph open) keeps this spec red; wire it back once fixed.
  "code-export.spec.ts": "known product bug, refreshGraph without open graph (TASK-126)",
};

export const PIPELINES = [
  "pipelines/ci/full.pipeline.kts",
  "pipelines/ci/quick.pipeline.kts",
  "pipelines/gates/contracts.pipeline.kts",
  "pipelines/maintenance/performance.pipeline.kts",
];
const TAGS = ["smoke", "domain", "full", "persistence", "accessibility", "perf"];

function globToRegExp(pattern) {
  let out = "";
  for (let i = 0; i < pattern.length; i++) {
    const ch = pattern[i];
    if (ch === "*" && pattern[i + 1] === "*") {
      out += ".*";
      i++;
      if (pattern[i + 1] === "/") i++;
    } else if (ch === "*") out += "[^/]*";
    else if (ch === "?") out += "[^/]";
    else out += ch.replace(/[.+^${}()|[\]\\]/g, "\\$&");
  }
  return new RegExp(`^${out}$`);
}

function listFiles(dir, suffix, base = dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listFiles(path, suffix, base));
    else if (entry.name.endsWith(suffix)) out.push(relative(base, path).split(sep).join("/"));
  }
  return out.sort();
}

function configInfo(root, configRelPath) {
  const path = join(root, "frontend", configRelPath);
  if (!existsSync(path)) return { grep: null, testMatch: null, testIgnore: null };
  const text = readFileSync(path, "utf8");
  const pickList = (key) => {
    const match = text.match(new RegExp(`${key}:\\s*\\[([^\\]]*)\\]`, "s"));
    return match ? [...match[1].matchAll(/["']([^"']+)["']/g)].map((m) => m[1]) : null;
  };
  const grep = text.match(/grep:\s*\/@(\w+)\//);
  return { grep: grep?.[1] ?? null, testMatch: pickList("testMatch"), testIgnore: pickList("testIgnore") };
}

export function inventory(root) {
  const pipelineTexts = PIPELINES.map((p) => readFileSync(join(root, p), "utf8"));
  const allText = pipelineTexts.join("\n");

  // ── Playwright specs (same coverage model as orphans.mjs) ──
  const testsDir = join(root, "frontend", "tests");
  const specs = listFiles(testsDir, ".spec.ts");
  const tagsBySpec = new Map(
    specs.map((spec) => [
      spec,
      new Set(TAGS.filter((tag) => new RegExp(`@${tag}\\b`).test(readFileSync(join(testsDir, spec), "utf8")))),
    ]),
  );
  const steps = [];
  const referencedConfigs = new Set();
  for (const text of pipelineTexts) {
    for (const match of text.matchAll(/playwright test([^\n"]*)/g)) {
      const args = match[1];
      const config = args.match(/--config=([\w./-]+)/)?.[1];
      if (!config) continue;
      referencedConfigs.add(config);
      steps.push({ config, files: [...args.matchAll(/tests\/([\w\-./]+\.spec\.ts)/g)].map((m) => m[1]) });
    }
  }
  const coveredSpecs = new Set();
  for (const step of steps) {
    const info = configInfo(root, step.config);
    for (const spec of specs) {
      const base = spec.split("/").pop();
      if (step.files.length > 0 && !step.files.includes(spec)) continue;
      if (step.files.length === 0 && info.testMatch) {
        const matches = info.testMatch.some((pattern) => {
          const re = globToRegExp(pattern);
          return re.test(spec) || re.test(base);
        });
        if (!matches) continue;
      }
      if (info.testIgnore?.some((pattern) => globToRegExp(pattern).test(spec))) continue;
      if (info.grep && !tagsBySpec.get(spec).has(info.grep)) continue;
      coveredSpecs.add(spec);
    }
  }
  const specOrphans = specs.filter((s) => !coveredSpecs.has(s) && !(s.split("/").pop() in KNOWN_EXCLUDED));

  // ── Rust test targets ──
  const workspaceAllTargets = /cargo test --workspace/.test(allText);
  const explicitRust = new Set();
  for (const match of allText.matchAll(/cargo test -p ([\w-]+)([^\n"]*)/g)) {
    const crate = match[1];
    for (const t of match[2].matchAll(/--test ([\w-]+)/g)) explicitRust.add(`${crate}:${t[1]}`);
    if (!/--test/.test(match[2])) explicitRust.add(`${crate}:*`);
  }
  const cratesDir = join(root, "crates");
  const crateNames = readdirSync(cratesDir, { withFileTypes: true })
    .filter((e) => e.isDirectory())
    .map((e) => e.name)
    .sort();
  const rustTargets = [];
  for (const crate of crateNames) {
    const testsPath = join(cratesDir, crate, "tests");
    if (existsSync(testsPath)) {
      for (const file of listFiles(testsPath, ".rs")) {
        if (file === "support/mod.rs") continue; // shared helper, exercised by its consumers
        const target = file.replace(/\.rs$/, "").split("/").pop();
        rustTargets.push({ id: `${crate}:${target}`, file: `crates/${crate}/tests/${file}` });
      }
    }
    const srcPath = join(cratesDir, crate, "src");
    if (existsSync(srcPath)) {
      const hasUnitTests = listFiles(srcPath, ".rs").some((f) =>
        /#\[test\]/.test(readFileSync(join(srcPath, f), "utf8")),
      );
      if (hasUnitTests) rustTargets.push({ id: `${crate}:lib`, file: `crates/${crate}/src` });
    }
  }
  const rustOrphans = rustTargets.filter(
    (t) =>
      !workspaceAllTargets &&
      !explicitRust.has(t.id) &&
      !explicitRust.has(`${t.id.split(":")[0]}:*`) &&
      !explicitRust.has(`${t.id.split(":")[0]}:${t.id.split(":")[1]}`),
  );

  // ── Tool test suites ──
  const toolTests = listFiles(join(root, "tools"), ".test.ts")
    .concat(listFiles(join(root, "tools"), ".test.mjs"))
    .map((f) => `tools/${f}`)
    .sort();
  const toolOrphans = toolTests.filter((file) => {
    const dir = file.split("/").slice(0, 2).join("/"); // tools/<name>
    const base = file.split("/").pop();
    return !allText.includes(dir) || !(allText.includes("npm test") || allText.includes(base));
  });

  // ── Playwright configs (info-level: visible, not blocking) ──
  const diskConfigs = [
    ...readdirSync(join(root, "frontend")).filter((n) => /^playwright.*\.config\.ts$/.test(n)),
    ...readdirSync(testsDir).filter((n) => /\.playwright\.config\.ts$/.test(n)).map((n) => `tests/${n}`),
  ].sort();
  const unreferencedConfigs = diskConfigs.filter((c) => !referencedConfigs.has(c));

  return {
    specs: { total: specs.length, covered: coveredSpecs.size, orphans: specOrphans },
    rust: { total: rustTargets.length, orphans: rustOrphans.map((t) => t.file) },
    tools: { total: toolTests.length, orphans: toolOrphans },
    configs: { total: diskConfigs.length, unreferenced: unreferencedConfigs },
  };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const root = process.argv[2] ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
  const inv = inventory(root);
  console.log(`playwright specs: ${inv.specs.covered}/${inv.specs.total} executed by pipelines`);
  console.log(`rust test targets: ${inv.rust.total} (${inv.rust.orphans.length} orphans)`);
  console.log(`tool test suites: ${inv.tools.total} (${inv.tools.orphans.length} orphans)`);
  console.log(`playwright configs: ${inv.configs.total} (${inv.configs.unreferenced.length} unreferenced, info)`);
  for (const c of inv.configs.unreferenced) console.log(`  CONFIG-NOT-IN-PIPELINE ${c}`);
  let failed = false;
  for (const [kind, orphans] of [["spec", inv.specs.orphans], ["rust", inv.rust.orphans], ["tool", inv.tools.orphans]]) {
    if (orphans.length > 0) {
      failed = true;
      console.log(`ORPHAN ${kind} suites (not executed anywhere): ${orphans.length}`);
      for (const o of orphans) console.log(`  ORPHAN ${o}`);
    }
  }
  if (failed) process.exit(1);
  console.log("suite inventory: PASS (every suite wired or explicitly excluded)");
}
