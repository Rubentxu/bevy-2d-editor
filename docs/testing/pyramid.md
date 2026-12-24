# Test pyramid — proportional suites, inventory, impact selection (TASK-244, R11)

Consolidation of the existing suites into one proportional pyramid.
Nothing here creates a new engine, registry, or tracker: pipelines stay
PipelineK (`pipelines/ci/{quick,full}.pipeline.kts`,
`pipelines/gates/contracts.pipeline.kts`,
`pipelines/maintenance/performance.pipeline.kts`), and every suite that
ran before TASK-244 still runs in the same gate, unchanged.

## Levels

| Level | What belongs there | Suites / witnesses |
| --- | --- | --- |
| L0 — pure Rust math & model | Deterministic math, documents, validation; no Bevy, no browser | `editor-model` lib (580 tests) + `crates/editor-model/tests/*`; analytic oracles (FK known values, skinning midpoint) |
| L1 — Bevy headless runtime | Real Bevy `World` propagation & service contracts, no window/GPU | `editor-bevy/tests/*` (incl. `rig_runtime`, TASK-237), `editor-application/tests/*` (incl. `rig_parity`, TASK-238), `gameplay-runtime/tests/*`, `editor-protocol/tests/*`; `differential_contract` (TASK-200) |
| L2 — offscreen render | Real GPU-less render to image, replay/motion metrics | `examples-bevy-harness` ignored suites (`offscreen_render`, `production_render`, `shared_runtime_equivalence`) run explicitly with `--ignored` |
| L3 — Playwright real UX | Only what needs a real browser: DOM, focus, OPFS, WASM-in-browser | `frontend/tests/**/*.spec.ts` cohorts wired in `full.pipeline.kts` |

Rule of thumb (already the house pattern, now inventoried): if the
behaviour half can be decided headlessly, it lives at L0/L1 and the
Playwright spec keeps only the chrome half — see the GUI-coverage
mapping header in `crates/editor-application/tests/differential_contract.rs`.

## Oracle reuse (no new fixtures machinery)

- **Differential parity (service/port/CLI/MCP)** — `rig_parity.rs`:
  one scenario, per-step rig revisions + byte-equal errors across
  adapters. Agreement oracle: catches adapter divergence, *not* a
  wrong shared primitive (see mutation record below).
- **Headless-vs-Bevy witness** — `rig_runtime.rs`: pure FK
  (`evaluate_fk_with_root`) vs Bevy `GlobalTransform` propagation
  within `RIG_RUNTIME_TOLERANCE`, clip events exact. Analytic oracle
  through a second engine: catches a wrong pure primitive.
- **Analytic unit oracles** — `editor-model` rig/skinning tests with
  hand-computed values (90°/45° FK chains, pivot behaviour,
  `to_placement` ≡ `to_affine`).
- **Packaging oracle** — `tools/wasm-build` fixture tests (TASK-243).
- **Render oracle** — `offscreen_render`: same-renderer golden capture
  + replay/motion tolerances (no committed golden PNGs by convention).

## Suite inventory without orphans

`node tools/pipeline-inventory/inventory.mjs` (TASK-244) is a superset
of `orphans.mjs` (kept unchanged as the spec-only check). It counts, per
kind, what is on disk vs what a pipeline executes:

| Kind | On disk | Executed | Orphans |
| --- | --- | --- | --- |
| Playwright specs | 182 | 181 | 0 unexpected (1 known exclusion) |
| Rust test targets (`tests/*.rs` + crates with `#[test]` in `src/`) | 168 | 168 via workspace all-targets step | 0 |
| Tool suites (`tools/**/*.test.*`) | 7 | 7 | 0 |
| Playwright configs | 69 | 68 referenced | 1 info: `playwright.config.ts` |

Deliberate exclusions stay visible in the output, never silent:
`code-export.spec.ts` (known product bug, TASK-126) and the
unreferenced default `playwright.config.ts` (info-level). Wired into
`quick.pipeline.kts` and `contracts.pipeline.kts` as additive
`suite-inventory` stages; the tool's own tests run in
`contracts.pipeline.kts` (`suite-inventory-tool-tests`).

Limit: tool-suite wiring is matched at directory level (`npm test` in
the tool's pipeline block), not per-file; Rust wiring relies on the
workspace all-targets step text in `full.pipeline.kts`.

## Impact selection with full fallback

`node tools/pipeline-inventory/selection.mjs --files <paths>` prints a
JSON plan (level-tagged focal commands) instead of the full battery:

- changed test file → exactly its `--test` target;
- changed `src/` → owning crate `--lib` + its test targets, plus
  declared dependent witnesses (`editor-model` → `rig_parity` +
  `rig_runtime`; `gameplay-runtime` → `differential_contract`);
- `frontend/tests/*.spec.ts` → that spec only (L3);
- docs-only → inventory re-check, no product suites.
- **Fallback to FULL** (`cargo test --workspace --all-targets`) on any
  uncertainty: `Cargo.toml`/`Cargo.lock`/`.cargo/`, `pipelines/`,
  `tools/pipeline-inventory/` itself, unknown paths, >2 crates, or
  `--full`. The selector only prints the plan; running the full gate
  remains the integration step (`full.pipeline.kts`).

## Measurement (method + before/after)

Method: focal commands only, always
`CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p <crate> --lib|--test <name>`
(never a bare `--workspace` run by the worker), wall time via bash
`TIMEFORMAT`, at HEAD `7337846` (before) vs this change (after), same
worktree target dir. "Warm" = test binary already built; the first
build in a fresh target is compile-dominated and recorded separately.

| Suite | Before (warm) | After (warm) | Tests |
| --- | --- | --- | --- |
| `editor-model --lib` | 0.55 s | 0.54 s | 580 passed → 580 passed |
| `rig_parity` | 3.0 s | 11.6 s* | 1 passed → 1 passed (test body 2.25 s → 2.03 s) |
| `wasm-build` tool tests | 0.23 s | 0.25 s | 10 pass → 10 pass |
| `orphans.mjs` | 0.32 s | 0.27 s | PASS (182 specs) → PASS |
| `inventory.mjs` (new) | — | 0.27 s | PASS (182/168/7/69) |
| `inventory.test.mjs` (new) | — | 0.38 s | 7 pass |

\* The after `rig_parity` wall includes the one-time relink of
`editor-model` dependents after the mutation experiment below was
reverted; the test body itself is unchanged (2.03 s vs 2.25 s).

Coverage preservation: identical test counts before/after (580 / 1 /
10), no suite removed or weakened; pipeline changes are additive stages
only (`git diff` shows no deleted stage or assertion).

Cold-compile reference (first build in this worktree's fresh target):
`editor-model --lib` 60.6 s wall, `rig_parity` stack 336 s wall —
compile cost dominates cold runs, which is why the quick gate's ≤60 s
objective (TASK-243 baseline, 69.4 s warm there) is a compile-cache
property, not a suite-count property. This change does not alter
quick-gate Rust cost (additive stages are node-only, <0.3 s).

## Deliberate-failure (mutation) record

Method: one-line sign flip in `BoneLocalTransform::to_affine`
(`crates/editor-model/src/rig.rs:211`,
`rotation_rad(self.rotation_rad)` → `rotation_rad(-self.rotation_rad)`),
run the focal suites, then revert with `git checkout -- <path>` and
re-run. Declared in advance: Bevy spawn uses `to_placement` (unmutated
sign), pure FK uses `to_affine` (mutated).

| Profile | Under mutation | Reading |
| --- | --- | --- |
| L0 `editor-model --lib` | **FAIL, exit 101** — 18 named failures incl. `fk_chain_known_values_90_and_45_degrees`, `to_placement_matches_to_affine_with_pivot`, skinning/slots fixtures | Analytic oracle detects the wrong primitive |
| L1 `rig_parity` (differential) | PASS (1 passed, 2.04 s) | Expected: all adapters share the mutated FK, so cross-adapter agreement is preserved. Agreement ≠ correctness |
| L1 `rig_runtime` (headless vs Bevy) | NOT_RUN in this sandbox (see Limits) | By construction it compares mutated pure FK against unmutated Bevy propagation and must fail; not executed here, not claimed |

After revert: `editor-model --lib` 580 passed. The pyramid needs both
oracle kinds: L0 analytic values catch shared-primitive faults;
L1 differential contracts catch per-adapter divergence.

## Limits

- `editor-bevy` test targets (incl. `rig_runtime`) did not compile in
  this sandbox: the dev-dependency `bevy` audio feature needs
  `alsa.pc`/`libasound`, absent here (`pkg-config --modversion alsa`
  fails). Declared NOT_RUN for this worktree; TASK-237's own evidence
  stands upstream. No shim was fabricated.
- Full pipeline, Playwright cohorts, and offscreen GPU suites were not
  executed by this change (proportional focal verification only);
  integration gating stays with the full pipeline/supervisor.
- Quick-gate ≤60 s objective remains unmet for compile reasons
  documented in TASK-243; TASK-244 neither fixes nor worsens it.
