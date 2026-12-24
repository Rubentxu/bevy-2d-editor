// Suite inventory (TASK-244, R11; shared spec model TASK-262): every test
// suite in the repo must be executed by a PipelineK gate or carry an
// explicit, visible exclusion. Superset of orphans.mjs (which stays as the
// Playwright-spec check); both share spec-coverage.mjs.
//   - Playwright specs   frontend/tests/**/*.spec.ts
//   - Rust test targets  crates/*/tests/*.rs (+ crates with #[test] in src/)
//   - Tool test suites   tools/**/*.test.{ts,mjs}
//   - Gallery entries    gallery/*.gallery.json (executed by the
//     TASK-272 corpus: `cargo test -p editor-application --test gallery_corpus`)
//   - Playwright configs frontend/playwright*.config.ts (+ tests/*.playwright.config.ts)
// Coverage sources: explicit args in a pipeline step, or the workspace
// all-targets cargo step (full.pipeline.kts `rust-workspace`), or an
// explicit `-p <crate> --test <name>` / `npm test` in the tool's dir.
// Exit 1 on unexpected orphans. Known exclusions stay visible, never silent.
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { KNOWN_EXCLUDED, specCoverage, listFiles } from "./spec-coverage.mjs";

export { KNOWN_EXCLUDED };

export function inventory(root) {
  const cov = specCoverage(root);
  const allText = cov.pipelineTexts.join("\n");

  // ── Playwright specs (shared coverage model) ──
  const coveredSpecs = new Set(cov.coveredBy.keys());
  const specOrphans = cov.specs.filter(
    (s) => !coveredSpecs.has(s) && !(s.split("/").pop() in KNOWN_EXCLUDED),
  );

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

  // ── Gallery corpus (TASK-272) ──
  // Entries are discovered from gallery/*.gallery.json on disk (no
  // hand list). They are executed by the gallery_corpus test target,
  // which derives its fixtures from the same manifests; wiring means
  // some pipeline runs that target explicitly (the contracts
  // `gallery-corpus` stage). The full gate's workspace step also
  // executes the target, but only the explicit stage declares the
  // corpus wiring — removing it flags the entries here.
  const galleryDir = join(root, "gallery");
  const galleryFiles = existsSync(galleryDir)
    ? readdirSync(galleryDir)
        .filter((f) => f.endsWith(".gallery.json"))
        .sort()
    : [];
  const galleryWired = allText.includes("--test gallery_corpus");
  const galleryOrphans = galleryWired ? [] : galleryFiles.map((f) => `gallery/${f}`);

  return {
    specs: { total: cov.specs.length, covered: coveredSpecs.size, orphans: specOrphans },
    rust: { total: rustTargets.length, orphans: rustOrphans.map((t) => t.file) },
    tools: { total: toolTests.length, orphans: toolOrphans },
    gallery: { total: galleryFiles.length, orphans: galleryOrphans },
    configs: { total: cov.diskConfigs.length, unreferenced: cov.unreferencedConfigs },
  };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const root = process.argv[2] ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
  const inv = inventory(root);
  console.log(`playwright specs: ${inv.specs.covered}/${inv.specs.total} executed by pipelines`);
  console.log(`rust test targets: ${inv.rust.total} (${inv.rust.orphans.length} orphans)`);
  console.log(`tool test suites: ${inv.tools.total} (${inv.tools.orphans.length} orphans)`);
  console.log(`gallery entries: ${inv.gallery.total} (${inv.gallery.orphans.length} orphans)`);
  console.log(`playwright configs: ${inv.configs.total} (${inv.configs.unreferenced.length} unreferenced, info)`);
  for (const c of inv.configs.unreferenced) console.log(`  CONFIG-NOT-IN-PIPELINE ${c}`);
  let failed = false;
  for (const [kind, orphans] of [["spec", inv.specs.orphans], ["rust", inv.rust.orphans], ["tool", inv.tools.orphans], ["gallery", inv.gallery.orphans]]) {
    if (orphans.length > 0) {
      failed = true;
      console.log(`ORPHAN ${kind} suites (not executed anywhere): ${orphans.length}`);
      for (const o of orphans) console.log(`  ORPHAN ${o}`);
    }
  }
  if (failed) process.exit(1);
  console.log("suite inventory: PASS (every suite wired or explicitly excluded)");
}
