// Capability coverage map (TASK-563, R15 LUMI-09): the honest matrix of
// declared capabilities x surfaces, derived from the product catalog —
// never a second hand-kept catalog — contrasted with executable
// witnesses actually found in wired test sources.
// Companion to inventory.mjs / orphans.mjs / budget.mjs (same trio
// pattern: exported pure core + CLI over the real repo).
//
// Sources (all on disk, all derived):
//   - Catalog: crates/editor-protocol/capabilities.json, the golden
//     checked by the capability_inventory test against the executable
//     inventory in crates/editor-protocol/src/inventory.rs (TASK-171).
//     Matrix cells derive from status + surfaces + ui_only_surfaces
//     exactly as the parity matrix does (TASK-287 literal fields):
//     surface not declared -> not-applicable (lack of exposure, never
//     an evidence gap); declared ui-only surface -> ui-only; else
//     available. This reproduces the R15 cobertura.tsv projection
//     cell-for-cell; the TSV itself is NOT kept or read here.
//   - Passports (same golden): verified/evidence are DECLARATION
//     signals derived from the adapter crate's contract gate as a
//     class (verified_of in inventory.rs). They are reported as its
//     own signal and never upgraded into a per-operation witness.
//   - Behavior-test corpora (execution-class witnesses only):
//       native   crates/editor-application/tests/*.rs,
//                crates/editor-bevy/tests/*.rs
//       GUI      frontend/tests/**/*.spec.ts (wired set from
//                specCoverage, TASK-262 model)
//       unit     frontend/src/**/*.test.ts (node proofs)
//     crates/editor-protocol/tests are declaration-coherence tests
//     (they observe the catalog, not an operation's effect) and
//     production src/ is the implementation, not a test: neither
//     counts as an execution witness here (AC1: only tests with
//     observed effect associate).
//   - Nominal witness: the exact capability id as a quoted literal in
//     a corpus file. Producer signal (secondary, weaker): the
//     operation suffix (after the last dot) as a whole word in a
//     native behavior file that also nominally witnesses the same
//     family — e.g. service-level paint_tile exercise inside
//     scene_cli.rs without the literal "asset.paint_tile". Generic
//     verb suffixes never signal (stoplist below).
//   - Wiring orphans come from inventory() (single source; this tool
//     adds no second orphan model). Receipt freshness is reported
//     only against caller-supplied head+treeKey via the shared
//     contract (tools/pipeline-receipts/receipt-contract.mjs), like
//     selection.mjs; it never changes a verdict: gate-level receipts
//     do not attribute execution per capability.
//
// Broken-reference candidates are dotted literals in behavior corpora
// naming no catalog id, restricted to operation-shaped suffixes (a
// catalog operation suffix or a generic verb) so gallery entry ids,
// fixture file names and UI action ids sharing the dotted shape are
// not flagged as capability references; gallery entry ids derived
// from gallery/*.gallery.json are excluded explicitly. Native-corpus
// candidates gate --check; frontend-corpus candidates are reported
// for review (action-catalog ids live outside this catalog).
//
// Verdicts per capability:
//   con-testigo                nominal witness in native or GUI corpus
//   solo-unidad                nominal witness only in node proofs
//   declarado-sin-testigo      passport verified, no nominal witness
//                              (token sub-signal reported separately)
//   sin-evidencia              no nominal witness, passport unverified
// Per-cell gaps additionally separate "no evidence anywhere" from
// "evidence on other surfaces, none on this one" (gui vs native vs
// web-mcp). Exit 0 by default (gaps are the honest map, not a gate
// failure); --check exits 1 only on broken capability references
// (test literals naming ids the catalog does not declare, aliases
// derived from inventory.rs tool-name rules excepted).
// Usage:
//   node tools/pipeline-inventory/capability-coverage.mjs [root]
//        [--matrix] [--check] [--receipt-head <sha> --receipt-tree <key>]
import { existsSync, readFileSync } from "node:fs";
import { join } from "node:path";
import { performance } from "node:perf_hooks";
import { fileURLToPath } from "node:url";
import { listFiles, specCoverage } from "./spec-coverage.mjs";
import { inventory } from "./inventory.mjs";
import { readReceipt, receiptProblems } from "../pipeline-receipts/receipt-contract.mjs";

export const SURFACES = ["gui", "cli", "sdk", "mcp", "web-mcp", "code-mode"];
export const CATALOG_REL = "crates/editor-protocol/capabilities.json";
const NATIVE_SURFACES = new Set(["cli", "sdk", "mcp", "code-mode"]);
// Operation suffixes too generic to attribute a producer signal.
const GENERIC_SUFFIXES = new Set([
  "create", "delete", "remove", "rename", "list", "open", "save", "get",
  "describe", "inspect", "query", "resolve", "preview", "apply", "reject",
  "add", "set", "run", "bind", "unbind",
]);
// TASK-196: the frontend-only edit.undo passport registers on WebMCP
// under its session name; the only hand alias, straight from
// webmcp_tool_name_for in inventory.rs.
const TOOL_ALIASES = { "scene.undo": "edit.undo" };

export function loadCatalog(root) {
  const path = join(root, CATALOG_REL);
  if (!existsSync(path)) throw new Error(`capability catalog not found: ${CATALOG_REL}`);
  const golden = JSON.parse(readFileSync(path, "utf8"));
  if (!Array.isArray(golden.capabilities)) throw new Error(`${CATALOG_REL}: no capabilities array`);
  return {
    version: golden.version ?? null,
    capabilities: golden.capabilities,
    passportsById: new Map((golden.passports ?? []).map((p) => [p.id, p])),
  };
}

// Matrix cell availability for one surface (no evidence involved).
// Undeclared surfaces split (AC1): exception-declared MCP/CodeMode
// exclusions (passport exception marker, inventory.rs exception_of)
// are "not-applicable"; every other undeclared surface is simply
// "not-exposed". Both collapse to the R15 TSV's not-implemented cell.
export function deriveCell(cap, surface, passport = null) {
  if (!cap.surfaces.includes(surface)) {
    const exc = passport?.exception ?? null;
    if (exc && exc.startsWith("MCP/CodeMode not applicable:") && (surface === "mcp" || surface === "code-mode")) {
      return "not-applicable";
    }
    return "not-exposed";
  }
  if ((cap.ui_only_surfaces ?? []).includes(surface)) return "ui-only";
  if (cap.status === "ui-only") return "ui-only";
  return "available";
}

export function deriveMatrix(catalog) {
  return catalog.capabilities.map((cap) => ({
    id: cap.id,
    cells: Object.fromEntries(SURFACES.map((s) => [s, deriveCell(cap, s, catalog.passportsById?.get(cap.id) ?? null)])),
  }));
}

const suffixOf = (id) => id.slice(id.lastIndexOf(".") + 1);
const familyOf = (id) => id.split(".")[0];

function nominalIn(text, id) {
  return text.includes(`"${id}"`) || text.includes(`'${id}'`) || text.includes("`" + id + "`");
}

function tokenIn(text, id) {
  const suffix = suffixOf(id);
  if (suffix.length < 6 || GENERIC_SUFFIXES.has(suffix)) return false;
  // Delimiters are non-alphanumeric (underscore included) so snake_case
  // compounds count: anim_clip_rename_cascade.. matches clip_rename,
  // paint_tile_inner( matches paint_tile. Still a weak signal.
  const esc = suffix.replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
  return new RegExp(`(^|[^a-z0-9])${esc}([^a-z0-9]|$)`).test(text);
}

// Corpus texts keyed by repo-relative path (specs keyed tests-relative
// so they join specCoverage's coveredBy set directly).
export function collectCorpus(root) {
  const read = (rel) => readFileSync(join(root, rel), "utf8");
  const rust = new Map();
  for (const crate of ["editor-application", "editor-bevy"]) {
    const dir = join(root, "crates", crate, "tests");
    if (!existsSync(dir)) continue;
    for (const f of listFiles(dir, ".rs")) {
      if (f === "support/mod.rs") continue; // shared helper, not a test
      const rel = `crates/${crate}/tests/${f}`;
      rust.set(rel, read(rel));
    }
  }
  const specs = new Map();
  for (const f of listFiles(join(root, "frontend", "tests"), ".spec.ts")) {
    specs.set(f, read(`frontend/tests/${f}`));
  }
  const nodeProofs = new Map();
  const srcDir = join(root, "frontend", "src");
  if (existsSync(srcDir)) {
    for (const f of listFiles(srcDir, ".test.ts")) {
      const rel = `frontend/src/${f}`;
      nodeProofs.set(rel, read(rel));
    }
  }
  return { rust, specs, nodeProofs };
}

// Tool-name aliases derivable from catalog entries by the same rules
// as inventory.rs (mcp_tool_name_for / webmcp_tool_name_for): test
// literals using derived tool names are references, not broken refs.
export function derivedAliases(capabilities) {
  const aliases = new Set(Object.keys(TOOL_ALIASES));
  for (const cap of capabilities) {
    if (cap.api === "editor-lens") aliases.add(`lens.${cap.operation}`);
    if (cap.api === "editor-playtest") aliases.add(`playtest.${cap.operation}`);
    if (cap.api === "editor-mcp") aliases.add(cap.operation);
  }
  return aliases;
}

// Impact score for one evidence-gap capability (TASK-563 AC3):
//   score = risk x frequency x gapFactor / cost
// risk: effect weight (external-write 3, write 2, read 1) — writes
//   outside the process regress furthest.
// frequency: declared surface breadth (surfaces.length) — the only
//   on-disk usage-opportunity proxy this tool claims; no usage
//   telemetry exists in the repo to do better honestly.
// gapFactor: 1.0 no signal at all; 0.85 passport-only without token;
//   0.6 passport-only with producer token (some indirect exercise
//   likely, still unattributed per operation).
// cost: cheapest lane that could close the gap (native focal Rust
//   1, GUI Playwright 3, WebMCP-only 4) — classes scaled by the
//   budget baseline legs (docs/testing/pyramid.md), not fake
//   per-test stopwatch numbers.
export const RISK_BY_EFFECT = { "external-write": 3, write: 2, read: 1 };
export function scoreGap(row) {
  const risk = RISK_BY_EFFECT[row.effect] ?? 1;
  const frequency = row.surfaces.length;
  const gapFactor = row.verdict === "sin-evidencia" ? 1.0 : row.tokenRust.length > 0 ? 0.6 : 0.85;
  const cost = row.gapSurfaces.some((s) => NATIVE_SURFACES.has(s))
    ? 1
    : row.gapSurfaces.includes("gui")
      ? 3
      : 4;
  return { risk, frequency, gapFactor, cost, score: (risk * frequency * gapFactor) / cost };
}

// Pure core: catalog + corpus texts + wiring inputs -> rows, broken
// references and the impact ranking. No filesystem, no subprocess.
export function analyzeCoverage({ capabilities, passportsById, corpus, wiredSpecs = new Set(), rustWired = true, galleryEntryIds = new Set() }) {
  const ids = new Set(capabilities.map((c) => c.id));
  const aliases = derivedAliases(capabilities);
  const prefixes = new Set(capabilities.map((c) => familyOf(c.id)));
  const operationSuffixes = new Set([
    ...capabilities.map((c) => suffixOf(c.id)),
    ...GENERIC_SUFFIXES,
  ]);

  const nominalFiles = (map, id, wiredOnly) =>
    [...map.entries()]
      .filter(([, text]) => nominalIn(text, id))
      .map(([file]) => file)
      .filter((file) => !wiredOnly || wiredSpecs.has(file));

  // Producer signal: token hit in a native file that nominally
  // witnesses at least one catalog capability (any family — e.g.
  // logic_animation_cli.rs nominally witnesses logic.* while its
  // anim_clip_rename_* test exercises anim ops at service level).
  const producerFiles = new Set();
  for (const cap of capabilities) {
    for (const f of nominalFiles(corpus.rust, cap.id, false)) producerFiles.add(f);
  }

  const rows = capabilities.map((cap) => {
    const cells = Object.fromEntries(SURFACES.map((s) => [s, deriveCell(cap, s, passportsById.get(cap.id) ?? null)]));
    const nomRust = rustWired ? nominalFiles(corpus.rust, cap.id, false) : [];
    const nomSpec = nominalFiles(corpus.specs, cap.id, true);
    const nomNode = nominalFiles(corpus.nodeProofs, cap.id, false);
    const tokRust = [...corpus.rust.entries()]
      .filter(([file, text]) => producerFiles.has(file) && tokenIn(text, cap.id))
      .map(([file]) => file);
    const passport = passportsById.get(cap.id) ?? null;
    const passportVerified = passport?.verified === true;
    const webmcpSpec = nomSpec.filter((f) => /webmcp/i.test(f) || /webmcp/i.test(corpus.specs.get(f) ?? ""));
    const webmcpNode = nomNode.filter((f) => /webmcp/i.test(f));
    let verdict;
    if (nomRust.length > 0 || nomSpec.length > 0) verdict = "con-testigo";
    else if (nomNode.length > 0) verdict = "solo-unidad";
    else if (passportVerified) verdict = "declarado-sin-testigo";
    else verdict = "sin-evidencia";
    const gapSurfaces = SURFACES.filter((s) => {
      if (cells[s] === "not-applicable" || cells[s] === "not-exposed") return false;
      if (s === "gui") return nomSpec.length === 0;
      if (s === "web-mcp") return webmcpSpec.length === 0 && webmcpNode.length === 0;
      return nomRust.length === 0; // native surfaces share dispatch (see header)
    });
    const hasEvidenceElsewhere =
      nomRust.length > 0 || nomSpec.length > 0 || nomNode.length > 0 || passportVerified || tokRust.length > 0;
    return {
      id: cap.id,
      api: cap.api,
      effect: cap.effect,
      status: cap.status,
      surfaces: cap.surfaces,
      cells,
      nominalRust: nomRust,
      nominalSpec: nomSpec,
      nominalNode: nomNode,
      tokenRust: tokRust,
      passportVerified,
      passportEvidence: passport?.evidence ?? null,
      verdict,
      gapSurfaces,
      // Evidence exists, just not on every declared surface.
      partialSurface: verdict === "con-testigo" && gapSurfaces.length > 0,
      hasEvidenceElsewhere,
    };
  });

  // Broken references (see header): operation-shaped dotted literals
  // with a catalog family prefix, naming no catalog id, alias or
  // gallery entry. Split by corpus kind: native candidates gate
  // --check, frontend candidates are review findings.
  const collectBroken = (maps) => {
    const broken = new Map();
    const literalRe = /["'`]([a-z][a-z0-9_-]*(?:\.[a-z][a-z0-9_-]*){1,2})["'`]/g;
    for (const corpusMap of maps) {
      for (const [file, text] of corpusMap) {
        for (const m of text.matchAll(literalRe)) {
          const ref = m[1];
          if (ids.has(ref) || aliases.has(ref) || galleryEntryIds.has(ref)) continue;
          if (!prefixes.has(familyOf(ref)) || !operationSuffixes.has(suffixOf(ref))) continue;
          if (!broken.has(ref)) broken.set(ref, new Set());
          broken.get(ref).add(file);
        }
      }
    }
    return [...broken.entries()]
      .map(([ref, files]) => ({ ref, files: [...files].sort() }))
      .sort((a, b) => a.ref.localeCompare(b.ref));
  };
  const brokenNative = collectBroken([corpus.rust]);
  const brokenFrontend = collectBroken([corpus.specs, corpus.nodeProofs]);

  // Ranking tie-breaks after score (all on-disk, declared): larger
  // unwitnessed family blind spot first, sin-evidencia before
  // declarado, fewer producer tokens first; id only stabilizes.
  const gapVerdicts = new Set(["sin-evidencia", "declarado-sin-testigo", "solo-unidad"]);
  const familyGapCount = new Map();
  for (const r of rows) {
    if (!gapVerdicts.has(r.verdict)) continue;
    const fam = familyOf(r.id);
    familyGapCount.set(fam, (familyGapCount.get(fam) ?? 0) + 1);
  }
  const ranking = rows
    .filter((r) => gapVerdicts.has(r.verdict))
    .map((r) => ({
      id: r.id,
      verdict: r.verdict,
      effect: r.effect,
      familyGapCount: familyGapCount.get(familyOf(r.id)) ?? 0,
      tokenCount: r.tokenRust.length,
      ...scoreGap(r),
    }))
    .sort(
      (a, b) =>
        b.score - a.score ||
        b.familyGapCount - a.familyGapCount ||
        (a.verdict === "sin-evidencia" ? 0 : 1) - (b.verdict === "sin-evidencia" ? 0 : 1) ||
        a.tokenCount - b.tokenCount ||
        a.id.localeCompare(b.id),
    );

  const counts = {};
  for (const r of rows) counts[r.verdict] = (counts[r.verdict] ?? 0) + 1;
  return { rows, brokenNative, brokenFrontend, ranking, counts };
}

function receiptState(root, head, treeKey) {
  if (!head || !treeKey) return { status: "not_checked", problems: [] };
  const path = join(root, "target", "pipeline-receipts", "contracts.json");
  const { receipt, problem } = readReceipt(path);
  if (problem) return { status: "absent-or-unreadable", problems: [problem], receiptHead: null };
  const problems = receiptProblems(receipt, { head, treeKey, source: "pipelines/gates/contracts.pipeline.kts" });
  return { status: problems.length === 0 ? "valid" : "stale-or-invalid", problems, receiptHead: receipt?.head ?? null };
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  const args = process.argv.slice(2);
  let root = join(fileURLToPath(import.meta.url), "..", "..", "..");
  for (let i = 0; i < args.length; i++) {
    const a = args[i];
    if (["--receipt-head", "--receipt-tree", "--root"].includes(a)) {
      if (a === "--root" && args[i + 1]) root = args[i + 1];
      i++; // skip the option value (never a root positional)
    } else if (!a.startsWith("--")) root = a;
  }
  const opt = (name) => {
    const i = args.indexOf(name);
    return i >= 0 ? args[i + 1] ?? null : null;
  };
  const t0 = performance.now();
  const catalog = loadCatalog(root);
  const cov = specCoverage(root);
  const inv = inventory(root);
  const rustWired = /cargo test --workspace/.test(cov.pipelineTexts.join("\n"));
  const corpus = collectCorpus(root);
  const galleryDir = join(root, "gallery");
  const galleryEntryIds = new Set(
    existsSync(galleryDir)
      ? [...listFiles(galleryDir, ".gallery.json")]
          .map((f) => { try { return JSON.parse(readFileSync(join(galleryDir, f), "utf8"))?.id; } catch { return null; } })
          .filter(Boolean)
      : [],
  );
  const { rows, brokenNative, brokenFrontend, ranking, counts } = analyzeCoverage({
    capabilities: catalog.capabilities,
    passportsById: catalog.passportsById,
    corpus,
    wiredSpecs: new Set(cov.coveredBy.keys()),
    rustWired,
    galleryEntryIds,
  });
  const receipt = receiptState(root, opt("--receipt-head"), opt("--receipt-tree"));
  const wallS = ((performance.now() - t0) / 1000).toFixed(3);

  console.log(`capability catalog: ${catalog.capabilities.length} capabilities (source ${CATALOG_REL}, version ${catalog.version})`);
  console.log(`matrix derivation: status+surfaces+ui_only_surfaces per cell; ${SURFACES.length} surfaces (${SURFACES.join(", ")})`);
  const cellCounts = Object.fromEntries(SURFACES.map((s) => [s, { available: 0, "ui-only": 0, "not-applicable": 0, "not-exposed": 0 }]));
  for (const r of rows) for (const s of SURFACES) cellCounts[s][r.cells[s]]++;
  for (const s of SURFACES) {
    const c = cellCounts[s];
    console.log(`  surface ${s}: available=${c.available} ui-only=${c["ui-only"]} not-applicable=${c["not-applicable"]} not-exposed=${c["not-exposed"]}`);
  }
  console.log(`evidence verdicts: ${Object.entries(counts).map(([k, v]) => `${k}=${v}`).join(" ")} (total ${rows.length})`);
  console.log(`passport signal (declaration, not per-op witness): verified=${rows.filter((r) => r.passportVerified).length}`);
  console.log(`wiring: specs declared covered=${inv.specs.covered}/${inv.specs.total} rust targets=${inv.rust.total} orphans(spec/rust/tool/node/gallery)=${inv.specs.orphans.length}/${inv.rust.orphans.length}/${inv.tools.orphans.length}/${inv.nodeTests.orphans.length}/${inv.gallery.orphans.length} (inventory.mjs; declared != executed)`);
  console.log(`contracts receipt (target/pipeline-receipts/contracts.json): ${receipt.status}${receipt.receiptHead ? ` head=${String(receipt.receiptHead).slice(0, 12)}` : ""} (gate-level only; never upgrades a capability verdict)`);
  for (const verdict of ["sin-evidencia", "solo-unidad", "declarado-sin-testigo"]) {
    const list = rows.filter((r) => r.verdict === verdict);
    if (list.length === 0) continue;
    console.log(`${verdict}: ${list.length}`);
    for (const r of list) {
      const extra = verdict === "declarado-sin-testigo" ? ` tokenRust=${r.tokenRust.length} [${r.tokenRust.join(",")}]` : "";
      console.log(`  ${r.id} effect=${r.effect} surfaces=${r.surfaces.join(",")} gaps=${r.gapSurfaces.join(",") || "-"}${extra}`);
    }
  }
  const partial = rows.filter((r) => r.partialSurface);
  console.log(`con-testigo but with per-surface gaps: ${partial.length}`);
  for (const r of partial.slice(0, 20)) console.log(`  PARTIAL ${r.id} gaps=${r.gapSurfaces.join(",")} rust=${r.nominalRust.length} spec=${r.nominalSpec.length} node=${r.nominalNode.length}`);
  if (partial.length > 20) console.log(`  PARTIAL ... and ${partial.length - 20} more (see docs/testing/capability-coverage.md)`);
  console.log(`broken capability references (native corpus, gates --check): ${brokenNative.length}`);
  for (const b of brokenNative) console.log(`  BROKEN-REF ${b.ref} in ${b.files.join(",")}`);
  console.log(`broken-reference candidates (frontend corpus, review only): ${brokenFrontend.length}`);
  for (const b of brokenFrontend) console.log(`  CANDIDATE ${b.ref} in ${b.files.join(",")}`);
  console.log("next-test ranking by impact (risk x frequency x gapFactor / cost; ties: family blind spot, verdict, tokens; top 10):");
  for (const r of ranking.slice(0, 10)) {
    console.log(`  ${r.id} score=${r.score.toFixed(2)} risk=${r.risk} (${r.effect}) frequency=${r.frequency} gapFactor=${r.gapFactor} cost=${r.cost} familyGaps=${r.familyGapCount} tokens=${r.tokenCount} verdict=${r.verdict}`);
  }
  console.log(`scan wall: ${wallS}s (cold/warm selector comparison in docs/testing/capability-coverage.md)`);
  if (args.includes("--matrix")) {
    console.log("matrix (capability<TAB>gui<TAB>cli<TAB>sdk<TAB>mcp<TAB>web-mcp<TAB>code-mode):");
    for (const r of rows) console.log([r.id, ...SURFACES.map((s) => r.cells[s])].join("\t"));
  }
  if (args.includes("--check") && brokenNative.length > 0) process.exit(1);
  console.log("capability coverage: PASS (map emitted; gaps listed above are findings, not failures)");
}
