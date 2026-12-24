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
| Rust test targets (`tests/*.rs` + crates with `#[test]` in `src/`) | 171 | 171 via workspace all-targets step | 0 |
| Tool suites (`tools/**/*.test.*`) | 8 | 8 | 0 |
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

## Test budget — versioned baseline (TASK-262)

`node tools/pipeline-inventory/budget.mjs --check` compares the live
inventory counts against `tools/pipeline-inventory/budget-baseline.json`
(commit `cbfd034`, measured before the TASK-262 dedup; outputs byte-identical
after): any orphan or any dropped suite total (coverage loss) fails.
Growth passes. The check runs as the `test-budget` stage of
`contracts.pipeline.kts` and as tests in `inventory.test.mjs`. Refresh
with `--write-baseline` (add `--gate` for the quick-gate legs; manual step).

Method (same before/after): node wall times; quick gate via
`bld rust pipelinek run pipelines/ci/quick.pipeline.kts`, warm = prebuilt
`$PWD/target`, cold = fresh `mktemp` `CARGO_TARGET_DIR` removed afterwards;
bash `TIMEFORMAT` cross-check. Budget: warm ≤ 60 s (R1 §6).

| Leg | Before (cbfd034) | After (TASK-262) |
| --- | --- | --- |
| `orphans.mjs` | 0.202 s PASS | 0.211 s PASS, output identical |
| `inventory.mjs` | 0.264 s PASS | 0.246 s PASS, output identical |
| `inventory.test.mjs` | 0.411 s, 7 pass | 0.346 s, 10 pass |
| `wasm-build.test.mjs` | 0.241 s, 10 pass | 0.219 s, 10 pass |
| Quick gate cold | 59.253 s SUCCESS (662M temp target) | 55.157 s SUCCESS |
| Quick gate warm | 19.724 s SUCCESS ≤ 60 s | 16.999 s SUCCESS ≤ 60 s |

Cold/warm variance between runs is machine/cache state (TASK-243 saw
69.4 s/69.4 s, TASK-246 37 s warm); no regression is attributable to
TASK-262 — it touches no Rust or quick-gate stage. First run in a fresh
worktree target measured 58.262 s SUCCESS (cold compile).

Duplication removed (measured): `orphans.mjs`/`inventory.mjs` shared
~70 duplicated lines (glob, config parsing, coverage scan, exclusions,
pipeline list — the lists had already diverged: `orphans.mjs` missed
`quick.pipeline.kts`). Both now import `spec-coverage.mjs`; both CLIs
and their pipeline stages are kept, outputs byte-identical. Retained,
measured: the two inventory stages stay in quick/contracts
(`orphans.mjs` leg 0.21 s, <1 % of the warm gate) so the spec-only check
remains explicit; the identical `npm ci` key-guard `sh()` snippet
(11 sites: full ×8, contracts ×2, performance ×1) stays — PipelineK
scripts here expose no shared shell function, and extraction would
touch every stage for zero runtime saving.

Deliberate-failure probe (TASK-262): temporary orphan spec
`zz-task262-probe.spec.ts` → `orphans.mjs`, `inventory.mjs` and
`budget.mjs --check` all exit 1 naming it; probe removed, all PASS
again. Rust mutation NOT_RUN here (no Rust touched; TASK-244 record
above stands).

## Gallery corpus — executable fixtures (TASK-272)

Every `gallery/*.gallery.json` entry (TASK-255: `platformer-kit`,
`composition-lab`, `character-creature`, `platformer-fragment`) runs
as an L1 fixture in `crates/editor-application/tests/gallery_corpus.rs`,
wired as the `gallery-corpus` stage of
`pipelines/gates/contracts.pipeline.kts` (the full gate also executes
the target via its workspace all-targets step). Discovery derives
from the manifests on disk — no parallel registry, no hand list in
the test: the corpus loads `gallery/` and resolves each entry
against its live package through the TASK-255 core
(`load_gallery_manifests`/`resolve_entry`/`gallery_preview`/
`gallery_instantiate`). Per entry, on a fresh temp project:
resolution (live identity/version, derived facts, cited test file),
preview (ready, or blocked by name for the fragment's declared
`kit.platformer` dependency; visible project files byte-identical
before/after — preview writes nothing), instantiation with state
asserted through the store (installed kit with recipes, installed
generators, Lab scene with 9 entities / 2 `Enemy`), and roundtrip
(state re-read through a reopened service, second preview blocked as
already installed, Lab instantiated twice byte-identical). The
fragment entry first proves the refused instantiate writes nothing,
then satisfies its dependency through the gallery itself. Screenshot
capture is NOT_RUN at this level by design (L1 headless SDK; L2
rendering stays with `examples-bevy-harness`).

Coverage grows, never shrinks: the corpus is one new Rust target
(`rustTotal` +1 vs the TASK-262 baseline) and the inventory now also
counts gallery entries (`galleryTotal`, baseline 4) — an entry with
no explicit `--test gallery_corpus` wiring is an orphan, and a
dropped entry fails `budget.mjs --check` as coverage loss, exactly
like the suite totals. All TASK-262 counts/legs are unchanged.

Method (same before/after): focal command only,
`CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-application --test gallery_corpus --locked`,
wall via `date +%s.%N` around the `bld` invocation, warm = prebuilt
target, in a clean worktree at `b63eb5a` (the shared tree carried
other workers' uncommitted WIP that did not compile; corpus evidence
is from HEAD + this change only). Budget: warm ≤ 30 s
(`budgets.galleryCorpusWarmMaxS` in `budget-baseline.json`), an
operational tripwire against order-of-magnitude growth of this L1
leg — no external objective exists for it, unlike the quick gate's
60 s. Cold has no budget (compile-cache property, TASK-243 style).

| Leg | Before (TASK-272) | After (TASK-272) |
| --- | --- | --- |
| `gallery_corpus` (new) | — (no corpus target) | 0.650 s warm PASS, 6 tests (body 0.08 s); cold first build in fresh target 3m26s |
| `gallery` (existing suite) | 5 passed | 5 passed, 2.789 s warm (regression, unchanged) |
| `inventory.test.mjs` | 10 pass | pass incl. gallery orphan/drop cases |
| `budget.mjs --check` | PASS | PASS (gallery 4, 0 orphans; no total below baseline) |

Deliberate-failure probe (TASK-272, AC2): the corpus stages a copy
of `gallery.platformer-kit` whose live `kit.json` version moved
`1.0.0` → `9.9.9` (cited test file staged, so drift is the sole
cause): resolution returns `resolves: false` naming the version
mismatch, and preview blocks naming `gallery.platformer-kit` —
the corpus fails exactly as the gallery verdict does. Inventory
side: a fixture gallery entry with no `--test gallery_corpus`
pipeline text is an orphan until the corpus stage wires it
(`inventory.test.mjs`).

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
