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

function pickPatterns(segment, key) {
  const list = segment.match(new RegExp(`${key}:\\s*\\[([^\\]]*)\\]`, "s"));
  if (list) return [...list[1].matchAll(/["']([^"']+)["']/g)].map((m) => m[1]);
  const single = segment.match(new RegExp(`${key}:\\s*["']([^"']+)["']`));
  return single ? [single[1]] : null;
}

// Per-project config model (TASK-478): the single declaration of a
// spec's cohort is its project's testMatch. The former top-level
// testMatch duplicating the union of all projects (domain/full) is
// gone: `union` derives it from the projects, so removing a file
// from its project really removes it from coverage (the duplicated
// global list used to mask exactly that removal, R10 probe). Configs
// that declare testMatch/grep/testIgnore only at top level (smoke,
// a11y, persistence, performance) keep working: projects inherit the
// top-level values for the keys they do not override, as Playwright
// itself resolves them. Returns { projects: [{name, grep, testMatch,
// testIgnore}], union } with union = ordered unique concatenation of
// project testMatches, or null when any project matches everything
// (no testMatch anywhere). A missing config yields no projects.
export function configProjects(root, configRelPath) {
  const path = join(root, "frontend", configRelPath);
  if (!existsSync(path)) return { projects: [], union: null };
  const text = readFileSync(path, "utf8");
  const anchoredIdx = text.search(/^\s*projects:\s*\[/m);
  const pIdx = anchoredIdx >= 0 ? anchoredIdx : text.search(/\bprojects:\s*\[/);
  const head = pIdx >= 0 ? text.slice(0, pIdx) : text;
  const headGrep = head.match(/grep:\s*\/@(\w+)\//)?.[1] ?? null;
  const headMatch = pickPatterns(head, "testMatch");
  const headIgnore = pickPatterns(head, "testIgnore");
  const fallback = { name: null, grep: headGrep, testMatch: headMatch, testIgnore: headIgnore };
  if (pIdx < 0) return { projects: [fallback], union: headMatch };
  const body = text.slice(pIdx);
  const starts = [...body.matchAll(/name:\s*"([^"]+)"/g)].map((m) => ({ name: m[1], at: m.index }));
  if (starts.length === 0) return { projects: [fallback], union: headMatch };
  const projects = starts.map((s, i) => {
    const seg = body.slice(s.at, i + 1 < starts.length ? starts[i + 1].at : undefined);
    return {
      name: s.name,
      grep: seg.match(/grep:\s*\/@(\w+)\//)?.[1] ?? headGrep,
      testMatch: pickPatterns(seg, "testMatch") ?? headMatch,
      testIgnore: pickPatterns(seg, "testIgnore") ?? headIgnore,
    };
  });
  const union = projects.some((p) => p.testMatch === null)
    ? null
    : [...new Set(projects.flatMap((p) => p.testMatch))];
  return { projects, union };
}

export function configInfo(root, configRelPath) {
  const { projects, union } = configProjects(root, configRelPath);
  if (projects.length === 0) return { grep: null, testMatch: null, testIgnore: null };
  return {
    grep: projects.find((p) => p.grep)?.grep ?? null,
    testMatch: union,
    testIgnore: projects.find((p) => p.testIgnore)?.testIgnore ?? null,
  };
}

// Static tag model (TASK-478): a tag counts only where Playwright can
// see it — a `tag:` array/string option or a quoted test title. A
// bare `@tag` mention in a comment (e.g. a header line) no longer
// counts: under a grep-filtered project it would claim coverage for
// tests Playwright never discovers. The dynamic --list contrast
// (playwright-discovery.mjs) remains the final truth.
// TASK-501 (R11-L): epistemic separation — specTags feeds only the
// DECLARATION side (what the static model believes a project
// declares). It is a heuristic over source text, never discovery or
// execution evidence: comments are stripped first (a quoted "@tag"
// inside a comment must not count, CI-04) but the strip is not
// string-aware, so a "//" inside a string literal can still hide or
// expose a title heuristically. Only a real --list (discovery) and a
// real gate run (execution) upgrade a declaration.
function stripComments(text) {
  return text
    .replace(/\/\*[\s\S]*?\*\//g, " ")
    .split("\n")
    .map((line) => {
      const at = line.indexOf("//");
      return at >= 0 ? line.slice(0, at) : line;
    })
    .join("\n");
}

export function specTags(text) {
  const code = stripComments(text);
  return new Set(
    TAGS.filter(
      (tag) =>
        new RegExp(`tag:\\s*\\[[^\\]]*@${tag}\\b`).test(code) ||
        new RegExp(`tag:\\s*["'\`]@${tag}\\b`).test(code) ||
        new RegExp(`["'\`][^"'\\\`\\n]*@${tag}\\b`).test(code),
    ),
  );
}

// Declared (project, file) pairs for one config, expanded against
// the specs on disk: a project with no testMatch declares every spec.
// Used by the discovery contrast as its expected side. This is the
// DECLARATION side only (TASK-501): pairs listed here are what the
// config intends, not what Playwright discovers or executes.
// testIgnore is honoured (TASK-501, CI-04): an ignored file is not
// declared by that project, because Playwright cannot discover it
// there by construction. TASK-513 (R12-J): testMatch is matched
// against the canonical tests-relative path only — never against
// the basename as a shortcut — so a bare-filename pattern declares
// the root spec of that name and never a same-named spec nested in
// another directory (which only a `**/` or exact-rel pattern
// declares). grep is deliberately NOT applied here: a
// declared pair whose grep matches no case must surface in the
// discovery contrast as zero-tests (mismatch), never be silently
// dropped from the expected side.
export function projectDeclarations(root, configRelPath) {
  const { projects } = configProjects(root, configRelPath);
  const specs = listFiles(join(root, "frontend", "tests"), ".spec.ts");
  return projects.map((p) => {
    const ignored = (spec) => (p.testIgnore ?? []).some((pattern) => globToRegExp(pattern).test(spec));
    if (p.testMatch === null) return { name: p.name, grep: p.grep, testIgnore: p.testIgnore, files: specs.filter((s) => !ignored(s)) };
    const files = specs.filter((spec) => {
      if (ignored(spec)) return false;
      return p.testMatch.some((pattern) => globToRegExp(pattern).test(spec));
    });
    return { name: p.name, grep: p.grep, testIgnore: p.testIgnore, files };
  });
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

  // Coverage is per project (TASK-478): a spec is covered by a bare
  // cohort step when some project of the config both declares it
  // (testMatch) and does not filter it out (grep tag, testIgnore).
  // TASK-501 (CI-04): a step naming explicit files INTERSECTS with
  // each project's testMatch instead of replacing it — a CLI file
  // filter cannot make Playwright discover a file the project does
  // not declare, so a file contradicting every project's testMatch
  // is uncovered (orphan), never credited. This map is the static
  // DECLARATION of coverage; discovery (playwright-discovery.mjs)
  // and execution (the gate runs themselves) are separate evidence
  // and are never inferred from this map.
  // A step whose config file is missing covers nothing: the old
  // reader treated it as match-everything and hid the breakage.
  const projectsCache = new Map();
  const projectsOf = (config) => {
    if (!projectsCache.has(config)) projectsCache.set(config, configProjects(root, config).projects);
    return projectsCache.get(config);
  };
  const coveredBy = new Map();
  for (const step of steps) {
    const projects = projectsOf(step.config);
    for (const spec of specs) {
      if (step.files.length > 0 && !step.files.includes(spec)) continue;
      const hit = projects.some((info) => {
        if (info.testMatch) {
          // TASK-513: canonical tests-relative path only (see
          // projectDeclarations); a CLI file filter and a project
          // testMatch both speak in exact relative paths, so a
          // nested homonym is never credited by a root pattern.
          const matches = info.testMatch.some((pattern) => globToRegExp(pattern).test(spec));
          if (!matches) return false;
        }
        if (info.testIgnore?.some((pattern) => globToRegExp(pattern).test(spec))) return false;
        if (info.grep && !tagsBySpec.get(spec).has(info.grep)) return false;
        return true;
      });
      if (hit) coveredBy.set(spec, [...(coveredBy.get(spec) ?? []), step.config]);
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
