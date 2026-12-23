// Spec orphan inventory: every frontend/tests/**/*.spec.ts must be executed by a PipelineK gate.
// Coverage = explicit file args in a playwright step, or config testMatch, filtered by config grep tag.
// Exit 1 on unexpected orphans; known exclusions below are deliberate and stay visible, never silent.
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, relative } from "node:path";
import { fileURLToPath } from "node:url";

const root = process.argv[2] ?? join(fileURLToPath(import.meta.url), "..", "..", "..");
// Deliberate exclusions: spec -> reason (must stay true; re-check before removing an entry).
const KNOWN_EXCLUDED = {
  // TASK-126: product bug (refreshGraph with no graph open) keeps this spec red; wire it back once fixed.
  "code-export.spec.ts": "known product bug, refreshGraph without open graph (TASK-126)",
};

const PIPELINES = [
  "pipelines/ci/full.pipeline.kts",
  "pipelines/gates/contracts.pipeline.kts",
  "pipelines/maintenance/performance.pipeline.kts",
];
const TAGS = ["smoke", "domain", "full", "persistence", "accessibility", "perf"];

function globToRegExp(pattern) {
  // Minimal Playwright-style glob: ** crosses directories, * stays within one segment.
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

function listSpecs(dir, base = dir) {
  const specs = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) specs.push(...listSpecs(path, base));
    else if (entry.name.endsWith(".spec.ts")) specs.push(relative(base, path));
  }
  return specs.sort();
}

function configInfo(configRelPath) {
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

function specTags(specPath) {
  const text = readFileSync(specPath, "utf8");
  return new Set(TAGS.filter((tag) => new RegExp(`@${tag}\\b`).test(text)));
}

const testsDir = join(root, "frontend", "tests");
const specs = listSpecs(testsDir);
const tagsBySpec = new Map(specs.map((spec) => [spec, specTags(join(testsDir, spec))]));

const steps = [];
const referencedConfigs = new Set();
for (const pipeline of PIPELINES) {
  const text = readFileSync(join(root, pipeline), "utf8");
  for (const match of text.matchAll(/playwright test([^\n"]*)/g)) {
    const args = match[1];
    const config = args.match(/--config=([\w./-]+)/)?.[1];
    if (!config) continue;
    referencedConfigs.add(config);
    steps.push({ config, files: [...args.matchAll(/tests\/([\w\-./]+\.spec\.ts)/g)].map((m) => m[1]) });
  }
}

const coveredBy = new Map();
for (const step of steps) {
  const info = configInfo(step.config);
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
    coveredBy.set(spec, [...(coveredBy.get(spec) ?? []), step.config]);
  }
}

const diskConfigs = [
  ...readdirSync(join(root, "frontend")).filter((name) => /^playwright.*\.config\.ts$/.test(name)).map((name) => name),
  ...readdirSync(testsDir).filter((name) => /\.playwright\.config\.ts$/.test(name)).map((name) => `tests/${name}`),
];
const unreferencedConfigs = diskConfigs.filter((config) => !referencedConfigs.has(config));

const orphans = specs.filter((spec) => !coveredBy.has(spec));
const unexpected = orphans.filter((spec) => !(spec in KNOWN_EXCLUDED));
const known = orphans.filter((spec) => spec in KNOWN_EXCLUDED);

console.log(`specs on disk: ${specs.length}`);
console.log(`specs executed by pipelines: ${coveredBy.size}`);
console.log(`known exclusions: ${known.length}`);
for (const spec of known) console.log(`  KNOWN-EXCLUDED ${spec} -- ${KNOWN_EXCLUDED[spec]}`);
console.log(`unreferenced configs (info): ${unreferencedConfigs.length}`);
for (const config of unreferencedConfigs) console.log(`  CONFIG-NOT-IN-PIPELINE ${config}`);
if (unexpected.length > 0) {
  console.log(`ORPHAN specs (not executed anywhere): ${unexpected.length}`);
  for (const spec of unexpected) console.log(`  ORPHAN ${spec} tags=${[...tagsBySpec.get(spec)].join(",") || "-"}`);
  process.exit(1);
}
console.log("orphan inventory: PASS (no unexpected orphans)");
