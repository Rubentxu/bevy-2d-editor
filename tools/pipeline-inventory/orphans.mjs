// Spec orphan inventory: every frontend/tests/**/*.spec.ts must be executed by a PipelineK gate.
// Coverage = explicit file args in a playwright step, or config testMatch, filtered by config grep tag.
// Exit 1 on unexpected orphans; known exclusions below are deliberate and stay visible, never silent.
// The coverage model lives in spec-coverage.mjs (TASK-262, shared with inventory.mjs).
import { join } from "node:path";
import { fileURLToPath } from "node:url";
import { KNOWN_EXCLUDED, specCoverage } from "./spec-coverage.mjs";

const root = process.argv[2] ?? join(fileURLToPath(import.meta.url), "..", "..", "..");

const { specs, tagsBySpec, coveredBy, unreferencedConfigs } = specCoverage(root);

const orphans = specs.filter((spec) => !coveredBy.has(spec));
const unexpected = orphans.filter((spec) => !(spec.split("/").pop() in KNOWN_EXCLUDED));
const known = orphans.filter((spec) => spec.split("/").pop() in KNOWN_EXCLUDED);

console.log(`specs on disk: ${specs.length}`);
// TASK-501: coveredBy is static DECLARATION (pipeline wiring), never
// discovery or execution evidence; the labels say so.
console.log(`specs declared covered by pipelines: ${coveredBy.size} (static declaration; discovery/execution not claimed)`);
console.log(`known exclusions: ${known.length}`);
for (const spec of known) console.log(`  KNOWN-EXCLUDED ${spec} -- ${KNOWN_EXCLUDED[spec.split("/").pop()]}`);
console.log(`unreferenced configs (info): ${unreferencedConfigs.length}`);
for (const config of unreferencedConfigs) console.log(`  CONFIG-NOT-IN-PIPELINE ${config}`);
if (unexpected.length > 0) {
  console.log(`ORPHAN specs (not executed anywhere): ${unexpected.length}`);
  for (const spec of unexpected) console.log(`  ORPHAN ${spec} tags=${[...tagsBySpec.get(spec)].join(",") || "-"}`);
  process.exit(1);
}
console.log("orphan inventory: PASS (no unexpected orphans)");
