// Rust heavy-target cohort pilot (TASK-395): definition + command builder.
//
// The six heaviest crates/editor-bevy/tests targets by source lines
// (rig_runtime_incremental 1529 lines is the outlier; each binary links
// the full Bevy stack at ~370-393 MB). Kept as separate --test targets
// in ONE cargo invocation: per-target process isolation is preserved
// (each test binary still runs in its own process; several spawn the
// editor-scene-cli/-mcp-server/-sdk-server siblings), and no target is
// merged, dropped or renamed — the suite inventory is unchanged.
//
// Measured decision (docs/testing/pyramid.md, TASK-395 section):
// build+run end-to-end shows NO demonstrated improvement under `bld`
// on this shared machine, so this cohort is NOT wired into any gate.
// The contracts gate already runs the whole crate in one invocation
// (`cargo test -p editor-bevy --locked`); focal per-target runs stay
// the documented fast path. This module only records the pilot cohort
// and prints its exact command for focal/manual use.
//
// Usage:
//   node tools/pipeline-inventory/rust-cohorts.mjs [--build-only]
import { fileURLToPath } from "node:url";

export const RUST_COHORT_PILOT = {
  task: "TASK-395",
  crate: "editor-bevy",
  targets: [
    "rig_runtime_incremental",
    "bsn_roundtrip_corpus",
    "rig_slots",
    "kernel_legacy_parity",
    "rig_runtime",
    "auto_layer_roundtrip",
  ],
};

// One `bld rust cargo test` invocation carrying every cohort target
// as its own --test flag (Cargo still builds and runs six separate
// binaries). `buildOnly` adds --no-run (compile+link measurement).
export function cohortCommand({ buildOnly = false } = {}) {
  const flags = RUST_COHORT_PILOT.targets.map((t) => `--test ${t}`).join(" ");
  const noRun = buildOnly ? " --no-run" : "";
  return `bld rust cargo test -p ${RUST_COHORT_PILOT.crate} ${flags} --locked${noRun}`;
}

const isMain = process.argv[1] && fileURLToPath(import.meta.url) === process.argv[1];
if (isMain) {
  console.log(cohortCommand({ buildOnly: process.argv.includes("--build-only") }));
}
