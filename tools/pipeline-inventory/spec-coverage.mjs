// Shared Playwright-spec coverage model (TASK-262): single source of truth
// for the logic that orphans.mjs and inventory.mjs previously duplicated
// (glob matching, config parsing, coverage scan, deliberate exclusions,
// pipeline list). The two CLIs diverged silently over time — e.g. this
// list once missed pipelines/ci/quick.pipeline.kts in orphans.mjs — so
// both now import from here. Coverage semantics are unchanged:
// a spec is covered when a pipeline `playwright test` step names it, or
// matches it via the config testMatch, filtered by config grep tag and
// testIgnore.
import { readdirSync, readFileSync, existsSync } from "node:fs";
import { join, relative, sep } from "node:path";

export const KNOWN_EXCLUDED = {
  // TASK-480: drained. The last entry (code-export.spec.ts, TASK-126
  // refreshGraph-with-no-graph-open bug) was revalidated with real WASM
  // after TASK-367 made the hook treat that state as the empty state;
  // the spec now runs in the Full cohort (playwright.full.config.ts),
  // so no deliberate exclusions remain.
};

export const PIPELINES = [
  "pipelines/ci/full.pipeline.kts",
  "pipelines/ci/quick.pipeline.kts",
  "pipelines/gates/contracts.pipeline.kts",
  "pipelines/maintenance/performance.pipeline.kts",
];

export const TAGS = ["smoke", "domain", "full", "persistence", "accessibility", "perf"];

export function globToRegExp(pattern) {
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

export function listFiles(dir, suffix, base = dir) {
  const out = [];
  for (const entry of readdirSync(dir, { withFileTypes: true })) {
    const path = join(dir, entry.name);
    if (entry.isDirectory()) out.push(...listFiles(path, suffix, base));
    else if (entry.name.endsWith(suffix)) out.push(relative(base, path).split(sep).join("/"));
  }
  return out.sort();
}

export function configInfo(root, configRelPath) {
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

export function specTags(text) {
  return new Set(TAGS.filter((tag) => new RegExp(`@${tag}\\b`).test(text)));
}

// Read every pipeline once and compute spec coverage.
// Returns { specs, tagsBySpec, coveredBy (spec -> [configs]), referencedConfigs,
//           diskConfigs, unreferencedConfigs, pipelineTexts }.
export function specCoverage(root) {
  const pipelineTexts = PIPELINES.map((p) => readFileSync(join(root, p), "utf8"));

  const testsDir = join(root, "frontend", "tests");
  const specs = listFiles(testsDir, ".spec.ts");
  const tagsBySpec = new Map(
    specs.map((spec) => [spec, specTags(readFileSync(join(testsDir, spec), "utf8"))]),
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

  const coveredBy = new Map();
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
      coveredBy.set(spec, [...(coveredBy.get(spec) ?? []), step.config]);
    }
  }

  const diskConfigs = [
    ...readdirSync(join(root, "frontend")).filter((n) => /^playwright.*\.config\.ts$/.test(n)),
    ...readdirSync(testsDir).filter((n) => /\.playwright\.config\.ts$/.test(n)).map((n) => `tests/${n}`),
  ].sort();

  return {
    specs,
    tagsBySpec,
    coveredBy,
    referencedConfigs,
    diskConfigs,
    unreferencedConfigs: diskConfigs.filter((c) => !referencedConfigs.has(c)),
    pipelineTexts,
  };
}
