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

## Workspace check, integration suites, receipt-gated close (TASK-326)

`pipelines/gates/contracts.pipeline.kts` gains `workspace-check`
(`cargo check --workspace --all-targets --locked`, compile-only),
the full `editor-application-tests` and `editor-bevy-tests` suites,
and a `record-contracts-receipt` stage in the TASK-296 quick-receipt
format. Before: quick ran only `editor-model --lib`, contracts ran
from `editor-application` only `gallery_corpus` and from
`editor-bevy` nothing — the TASK-305 E0063 and TASK-309 E0599 breaks
rotted on main until TASK-325. `budget.mjs --check` still PASS after
the pipeline edit (counts unchanged, no baseline refresh needed).

Method (TASK-262/272 style): wall via `date +%s.%N` around the `bld`
invocation; warm = prebuilt `$PWD/target`; cold = fresh `mktemp`
`CARGO_TARGET_DIR` (1.4G temp target, ALSA `alsa.pc` shim in a
`mktemp` `PKG_CONFIG_PATH`) removed after measuring. Measured at
HEAD `d40bdad` on the shared dirty tree — a concurrent TASK-328
session held uncommitted `Cargo.toml`/`Cargo.lock`, frontend
lockfile and `editor-mcp-server.rs` edits (HEAD later advanced to
`dcc0fa6` by that session); declared, not clean-tree evidence.

| Leg | Before (TASK-326) | After (TASK-326) |
| --- | --- | --- |
| `workspace-check` (new) | — (no stage; targets uncompiled in fast tiers) | cold 186.063 s exit 0; warm 147.210 s exit 0 |
| `editor-application` suite | 0 s in contracts (only `gallery_corpus`); direct run 381.797 s exit 101 (sibling note below) | stage-equivalent direct (build `editor-bevy` bins + `cargo test -p editor-application --locked`) 271.043 s exit 0, 477 passed; pipeline stage success (contracts run 3) |
| `editor-bevy` suite | 0 s in contracts; direct 279.434 s exit 0, 897 passed | same command as the stage; pipeline stage success (run 3) |
| quick gate (context) | — | 36.763 s exit 0; re-mint after tree moved 11.011 s exit 0 |

Deliberate-failure probe (AC2 discriminante): deleted the single
`allow_external_write: false,` line from the test `Cli` initializer
in `crates/editor-application/src/bin/editor-code-mode.rs`
(`grep -c` before = 1), then the stage command
`bld rust cargo check --workspace --all-targets --locked` →
exit 101, `error[E0063]: missing field allow_external_write in
initializer of Cli` at `editor-code-mode.rs:2582`. Restored with
`git checkout -- <file>` (0 diff lines after); bin re-check
`cargo check -p editor-application --bin editor-code-mode
--locked` exit 0. The break was never committed.

Two load/sibling flakes seen while measuring (neither deterministic):
the first direct application run failed only
`capabilities_command_serves_task171_inventory`
(`crates/editor-application/tests/scene_cli.rs:413`, served vs
protocol inventory) — these tests spawn cross-crate bins
(`editor-scene-cli`, `-mcp-server`, `-sdk-server`) via the
`CARGO_BIN_EXE` sibling fallback in the shared `target/debug/`, and
`-p editor-application` alone never rebuilds them (the sibling then
present contained `web-mcp` strings; current `crates/*/src` has
none). The stage prelude builds `editor-bevy` first; the
stage-equivalent rerun was green. Workspace runs never hit this
(all bins build first), which is why the TASK-325 supervision run
was green. Separately, `differential_contract` (30 s/response
timeout) timed out under concurrent-session load in contracts
run 2; focal direct green 60.870 s (body 49.12 s), green in run 3.

Contracts full-run record (3 attempts, `bld rust pipelinek run
pipelines/gates/contracts.pipeline.kts`): run 1, 6.265 s FAILURE at
`impact-selection-plan` — spawn E2BIG: untracked `frontend/target/`
residue (100k+ paths, not gitignored) blew the argv limit, a
pre-existing fragility hardened surgically in this change
(`grep -v '^frontend/target/'` plus a >60000-byte fallback to the
selector's full plan). Run 2, 244.197 s FAILURE at
`editor-application-tests` (differential timeout above; all stages
before, incl. `workspace-check`, success). Run 3, 537.209 s
FAILURE only at `frontend-static-gates` `prettier --check`
(`dir-body-0/sh-3`): 25 files warn, none modified in the tree;
`frontend/package-lock.json` is modified by the concurrent TASK-328
session and the stage's `npm ci` installs it. All 15 prior stages
succeeded in run 3, including the three new ones. This red is
pre-existing relative to TASK-326 (no frontend file touched);
full contracts green + contracts receipt minting are therefore
NOT_RUN here — PipelineK prints no per-stage walls, so "after"
walls above are the direct stage-command walls, declared as such.

Receipt integrity (TASK-402): one canonical fingerprint
(`tools/pipeline-receipts/tree-key.sh`, invoked by the JS consumer
instead of a reimplementation; byte-identical to the former JS
algorithm on fixtures incl. non-UTF-8 names), one shared validation
contract (`receipt-contract.mjs` behind both check CLIs, the minting
self-check, `backlog-close.mjs` and the `selection.mjs` status),
atomic publication (`record-receipt.sh`: temp file + shared-contract
self-validation + fsync + same-directory rename; concurrent readers
never observe a torn receipt), and stable in-run identity (pipelines
capture a start-tree stamp via `capture-start-tree.sh`; minting is
refused red when the tree changed mid-run). Capture/validation errors
fail closed: strict minting sites go red, lenient reuse sites degrade
to a full run, `backlog-close` blocks. Proof suite:
`tools/pipeline-receipts/receipts.test.mjs` (concurrency, write
failures, mid-run change, null/corrupt receipts), wired into the
contracts `suite-inventory-tool-tests` stage; quick keeps its stages
and budget (capture+mint add two ~0.2 s fingerprints on this tree).

Receipt-gated close (AC4): `scripts/backlog-close.mjs` verifies
quick + contracts receipts for current HEAD+tree (same fingerprint
formula; JS `treeKey` verified byte-identical to the shell stages),
requiring the quick checks plus contracts `workspace-check`,
`editor-application-tests`, `editor-bevy-tests`; only then runs
`backlog task edit <id> --status Done
--append-final-summary "<evidence>"`. `--dry-run` prints the exact
command and mutates nothing. Opt-in; direct CLI use unchanged.
Failure mode proven: stale quick receipt (head `6ce150f…`) +
missing contracts receipt → exit 1,
`CLOSE BLOCKED gate "contracts": missing receipt
target/pipeline-receipts/contracts.json; run: bld rust pipelinek
run pipelines/gates/contracts.pipeline.kts` (quick lines likewise).
Partial happy path proven: after a fresh quick receipt (11.011 s),
dry-run prints `RECEIPT OK quick` and still blocks on contracts;
scratch TASK-384 verified untouched (`status: To Do`), then deleted
(own scratch file). Full happy path (both receipts OK → real
close) NOT_RUN: no contracts receipt exists until the
`frontend-static-gates` red above is resolved and contracts runs
green; then re-run quick (tree-keyed) and close with the script.

## Browser cohort honesty — no false greens, no fixed waits (TASK-332)

Audit baseline: 11 `test.skip`/`fixme` sites and 494 `waitForTimeout(`
across 105 specs (325 s of fixed sleep per full pass). Scope here:
no spec may skip on a failure of the system under test, and the
smoke + a11y cohorts carry zero `waitForTimeout`. Verified by grep
over the six cohort files (`smoke`, `app-characterization`,
`capabilities-smoke`, `editor-ready`, `ux-a11y`,
`a11y-critical-paths`): no `waitForTimeout`, no `test.skip`, no
`fixme` remain there.

Skips removed or reclassified, by file:

- `code-editor.spec.ts` (3, runtime `if (!result.ok) test.skip()`):
  now throws with the WASM error named. Extra finding: the success
  value is a JSON string `{"ok":true,...}`, so reading `.ok` off it
  was always `undefined` — these three tests silently skipped on
  **every** run, not only when WASM failed. They now execute and
  pass (3/3, direct run).
- `asset-pipeline.spec.ts` (1, panel-absent skip): the
  `asset-files-browser` testid exists nowhere in `frontend/src`, so
  the test never ran. Rewritten against the `list_asset_files`
  binding it was meant to exercise (bridge shape per
  `services/asset-files.ts` `parseOpfs`); passes.
- `perf-multi-level-world.spec.ts`, `perf-tile-level.spec.ts`
  (1 each, `test.skip(!setup.ok)`): now throw naming the setup
  reason. Both specs pass (setup succeeds; run without the `bld`
  CPU slice, which would distort the budgets being measured —
  declared, not hidden).
- `ux-drag-dock.spec.ts`, `ux-tier2-panel-polish.spec.ts` (1 each,
  outline-header absent): now `expect(header).toBeVisible()` — a
  missing header fails. Both pass.
- `rust-source-navigation.spec.ts` (1 declared `test.skip`): the
  body seeded nothing (built a schema object, passed it nowhere,
  swallowed all errors, never selected the entity, asserted
  nothing after the click). Repaired on the proven
  `register_schema` pattern from `engine.spec.ts` (serde shape
  `crates/editor-model/src/schema.rs` `SourceLocation`), hierarchy
  click to render the ComponentCard, `expect.poll` on
  `__editorTest__.getEditorMode() === "code"`. Un-skipped; 2/2
  passes in verification runs.
- `ux-tier2-panel-polish.spec.ts` (2, OPFS): the only remaining
  `test.skip` calls in the tree. Both are environmental and counted
  NOT_RUN visibly: `testInfo.annotations` entry `type: "NOT_RUN"`
  plus skip reason `NOT_RUN: OPFS unavailable in this
  environment`. The `schemaVersion` test now probes OPFS first
  (probe failure ⇒ NOT_RUN; working OPFS + prefs file never landing
  ⇒ product failure via `expect.poll`, replacing a fixed 700 ms
  sleep past the 500 ms debounce).

Fixed waits removed from smoke/a11y (2):

- `app-characterization.spec.ts`: `waitForTimeout(1000)` ("wait for
  hierarchy") → `expect(panel.getByText("Entity 3")).toBeVisible()`.
- `capabilities-smoke.spec.ts`: `waitForTimeout(2_000)` pageerror
  soak → observable milestones: `engineInitState() === "ready"`
  (`__editorTest__`), `document.readyState === "complete"`, both
  main panels visible. Declared limit: no "idle forever" signal
  exists in the product, so an error raised after every milestone
  remains outside this test's reach — the fixed soak had the same
  horizon at 2 s, only dishonestly.

`capabilities-smoke` topbar verdict (pre-existing red, folded into
this task): the `>= 10` button count on `[data-testid="topbar"]`
was stale, not a missing-buttons defect. Live DOM probe (TASK-332,
vite dev on a scratch port): exactly **9** buttons inside the
topbar container — 3 legacy inert actions (Logic Code,
`topbar-refresh`, AI) + 6 menu triggers (File/Edit/View/Tools/Run/
Help, `frontend/src/data/menus.ts`). Undo/Redo/Save/Load live in
the sibling `.menubar-actions` group since TASK-359 (`16224a0`),
visible and clickable; nothing is missing. The assertion now
checks the composed contract by identity (>= 9 with the
composition named, six triggers visible, refresh attached,
undo/redo/save/load visible by testid).

Smoke cohort timing, before/after — same method both sides: a
temporary config byte-identical in selection/limits to
`frontend/playwright.smoke.config.ts` except port 53183 (the
pre-existing dev server on 5173 was neither used nor killed),
`bld e2e ./node_modules/.bin/playwright test -c <tmpconfig>
--reporter=line`, wall = `date +%s%N` around the whole command
(bld slice + vite spawn + mock-proxy reuse included), same
machine and session, HEAD `7b01cfd` before vs specs-only after.

| Run | Wall | Result |
| --- | --- | --- |
| before (warmup, discarded: vite cold dep cache) | 54.046 s | 38 passed, 1 failed (stale topbar count) |
| before (measured, warm) | 48.882 s | 38 passed, 1 failed (same) |
| after 1 | 45.545 s | 39 passed |
| after 2 | 45.785 s | 39 passed |
| after 3 | 45.446 s | 39 passed |
| after 4 | 45.813 s | 39 passed |
| after 5 | 46.921 s | 39 passed |

After-mean 45.902 s vs before-measured 48.882 s: −2.98 s (−6.1%),
consistent with the 3.0 s of nominal fixed sleep removed (1 s
hierarchy + 2 s soak). Five consecutive after-passes, zero flakes
(retries 0 in config), 39/39 each. The a11y cohort (untouched, was
already wait-free) ran green once: 6 passed.

## Quick budget measured + one RPC test client (TASK-334)

### Quick gate baseline (AC1)

Method (TASK-262): wall via `date +%s.%N` around
`bld rust pipelinek run pipelines/ci/quick.pipeline.kts`; warm =
`CARGO_TARGET_DIR=$PWD/target` (prebuilt), cold = fresh `mktemp`
`CARGO_TARGET_DIR` removed afterwards. Machine load 11–29 across
the session (declared; concurrent sessions share the box).
Measured at base `4b5e90b`→`6092f76` (HEAD advanced by a concurrent
frontend-only session mid-measurement; no Rust overlap).

The gate is **red before any Rust runs**: `frontend-node-tests`
fails in `tsc` with TS1343/TS2339 — `EditorGateway.ts:34` imports
`getEngineBridge` from `../engine-bridge` (added by `59652db`,
TASK-329), whose `import.meta.env.DEV` uses are illegal under the
stage's `--module commonjs`. Verified present at `4b5e90b` (the
`import.meta.env` uses predate TASK-385's `f1122b1`, which did not
touch them); owners are TASK-329/331, TASK-334 touched no frontend
route. PipelineK aborts on stage failure, so the cold run never
reaches cargo (temp target 0K) and `record-quick-receipt` never
runs. Literal gate walls and standalone successful-path legs:

| Leg | Wall | Result |
| --- | --- | --- |
| quick gate warm (`$PWD/target`) | 9.628 s | FAILURE at `frontend-node-tests` |
| quick gate cold (mktemp) | 9.474 s | FAILURE same stage; cargo never reached |
| `inventory.mjs` | 0.307 s | PASS |
| `pipelines-validate` | 3.037 s | PASS |
| `editor-model-lib` warm steady (2nd run) | 0.645 s | PASS, 645 passed (body 0.34 s) |
| `editor-model-lib` warm 1st run in `$PWD/target` | 30.102 s | PASS (rebuilds sha2 dependents after the profile change below) |
| `editor-model-lib` cold (fresh mktemp, 183M) | 34.194 s | PASS, 645 passed |

Successful-path composition ≈ 5.6 s of legs warm (~9.6 s including
PipelineK overhead, the failure wall as proxy) and ≈ 43 s cold
(34.194 s leg + ~5 s node legs + overhead) — inside the retained
TASK-295 header objectives (warm ≤15 s, cold ≤60 s), which the
header now cites with these measured values. `budget.mjs` top
`quickWarmMaxS` 60 → **30 s**: ~3× the 9.628 s warm proxy,
absorbing loaded-machine variance (the audit's load-22 warm 29 s
was the pre-trim gate; TASK-326's steady re-mint was 11.011 s).
`budget-baseline.json` records the literal failure walls
(`warmSuccess`/`coldSuccess` false — failure walls are not
success walls) with this decomposition in its method note; counts
unchanged (rustTotal 190 re-measured; `tests/support/mod.rs` is
not a test target). Quick-green remains NOT_RUN until the
frontend stage is fixed by its owners.

### One shared RPC client; the 25 s was server-side hashing (AC2)

The five `SdkClient` copies (differential_contract,
forest_adventure, sdk_persistent_server, composable_demo,
composition_lab) are now one client in
`crates/editor-application/tests/support/mod.rs` (the
`editor-bevy/tests/support/` pattern): `spawn` (default hang
guard 30 s, the former copies' value), `spawn_with_timeout`,
`call`/`call_with_timeout`, `send`/`read_response`,
`next_response` (TASK-330 `id: null` rejections), `args_ok`
(parsed stdout envelope; the differential copy discarded it —
callers ignoring the return are unchanged), `args` (raw tuple),
`write_raw_line` (oversized-line probe), `try_wait` (clean-
shutdown polls that poked `_child.0`). Composition-lab keeps its
10 s diagnostic guard (TASK-293) as `spawn_with_timeout` at its
two spawn sites. Wire behaviour is identical; unification is
timing-neutral by construction.

Per-test walls before/after — same method both sides:
`bld rust cargo test -p editor-application --test <file> <name>
--locked -- --exact --test-threads=1`, wall via `date +%s.%N`
around the `bld` invocation, sibling bins rebuilt fresh before
each side (`cargo build -p editor-bevy`, TASK-330 stale trap),
load ~25 before / ~29 after (declared).

| Test (spawns) | Before | After |
| --- | --- | --- |
| `differential_scenario_matches_across_applicable_adapters` (1) | 24.984 s | 3.607 s |
| `deliberate_divergence_is_detected_in_each_applicable_adapter` (2) | 49.999 s | 6.705 s |
| `level1_playthrough_wins_on_headless_persistent_and_bsn_adapters` (1) | 25.007 s | 3.732 s |
| `authored_project_persists_across_server_restart_and_relaunch` (2) | 49.567 s | 6.489 s |
| `persistent_server_args_runtime_cancel_and_export` (1) | 26.897 s | 4.238 s |
| `persistent_server_runtime_causal_evidence` (1) | 25.814 s | 3.866 s |
| `hop_pickups_authored_from_empty_wins_and_reopens` (2) | 51.814 s | 6.534 s |

Cause, with evidence (the ~25 s was never client waiting — no
sleeps exist in any copy beyond 200–500 ms shutdown polls in
`sdk_persistent_server`): a direct probe against
`editor-sdk-server` decomposed one session as ping 0.017 s,
args create 0.009 s, entity-create 0.005 s, **first
`runtime.launch` 25.395 s**, step 0.010 s, ping 0.001 s,
second launch 0.036 s. `strace -f -tt` showed the server main
thread reading its own 433 MB executable (0.4 s) inside the
first launch, then a 25.06 s userspace gap before writing the
response; three `gdb` backtraces sampled mid-launch all showed
the main thread in `sha2::sha256::x86::compress` → soft
`compress` ← `current_artefact_id` (`observability.rs:532`,
OnceLock): the first snapshot of each server process SHA-256s
the whole dev binary for the TASK-197 artefact binding. This
CPU (Xeon E5-2682 v4) has no SHA-NI, and at dev opt-level 1 the
soft implementation runs ~17 MB/s → ~25 s per server process
(twice-spawning tests paid it twice: ~50 s). In-process
headless adapters never call it, which is why the non-server
tests in the same files run in <1 s.

Fix: `[profile.dev.package.sha2]` and `[profile.dev.package.digest]`
at opt-level 3 in the workspace `Cargo.toml` (artefact identity
semantics unchanged — same SHA-256 over the same bytes; only the
computation speeds up: first launch 25.4 s → 2.9 s, ~140 MB/s;
sha2 alone measured 4.2 s, digest adds the rest, block-buffer
measured no further gain and was dropped). Residual per spawn
is that ~2.9 s hash of a 408 MB dev binary on a SHA-NI-less CPU:
single-spawn tests now finish <5 s; two-spawn tests ~6.5 s =
2× hash + <1 s scenario/cargo overhead (ignored lab slow test,
2 spawns: body 6.42 s). No timeout was lowered to make anything
pass; the configurable timeout remains a hang guard only.

### Contracts suites before/after (AC3)

`pipelinek run` admits no stage filter (verified in its usage
output), so — as in TASK-326 — the after-walls are the direct
stage-equivalent commands (ALSA shim via `PKG_CONFIG_PATH`,
`editor-bevy` bins built first), declared as such; a full
contracts run is NOT_RUN here. Before = TASK-326's record above;
after = this change, same commands, warm shared target:

| Suite | Before (TASK-326) | After (TASK-334) |
| --- | --- | --- |
| `editor-application` (stage-equivalent) | 271.043 s exit 0, 477 passed | 77.637 s exit 0, 480 passed, 0 failed (−193.4 s) |
| `editor-bevy` (stage-equivalent) | 279.434 s exit 0, 897 passed | 159.133 s exit 0, 899 passed, 0 failed (−120.3 s) |

The application delta is dominated by the seven tests above
(225 s → ~35 s of bodies); the bevy delta is consistent with
the same artefact-hash fix (bevy tests spawn the SDK server
sibling) plus load variance between sessions (TASK-326 measured
under a concurrent session; not isolated per-test, declared).
Pass-count growth (+3/+2) is intervening commits, not this
change; zero failures both sides. All five touched files are
green whole-file (differential 2, forest 5+1 ignored, sdk 5,
composable 6+1 ignored, lab 12+5 ignored) including the ignored
lab slow test run explicitly.

## One Playwright process per cohort (TASK-335)

`full.pipeline.kts` launched 54 `playwright test` processes (53 in
`playwright-cohort` plus the browser-free fake stage); it now launches
5 — one per cohort (smoke, domain, full, a11y, persistence; grep count
in the pipeline file). Former per-line file groups and the
cohort/per-task configs are absorbed as projects of the five cohort
configs (Playwright 1.66 per-project options), with the absorption
map below. No spec was lost and none was newly excluded: the
`--list` union before (861 tests) vs after (863) differs by exactly
the two TASK-340 specs that were orphaned until now (`chromium` in
domain/full kept its tag semantics — see the domain note).

Absorption map (spec → new home; every former line's files):

- smoke `chromium`: its 4 files + `task17-sceneapi-fake` /
  `task18-asset-logic-fake` (former fake stage; no page fixture, so
  no browser launches for them).
- domain `chromium` (tag filter kept): the 45 files of the former
  domain lines. domain `dedicated` (single worker): former
  `tests/task30` + `tests/task36` isolated-port harness specs.
- full `chromium`: the 58 `@full` files of the former full lines
  (minus `serial` below; project name kept because committed
  screenshot baselines embed it — keyboard-shortcuts).
- full `serial` (single-worker project): webmcp-real-session,
  rig-studio, atlas-studio, atlas-texture-set, sprite-studio,
  rig-instances (former `--workers=1` lines).
- full `tasks`: cohort-tasks' 26 files + the 2 TASK-340 specs.
- full `dedicated` (single-worker project): task269-playground +
  the 14 TASK-383 titulars (task343/345/350/358/362/363/364/365/
  366/367/369/379/380/382).
- full `wide` (1600x1000): cohort-wide's 29 files (incl. task60).
- full `w800` (1280x800): cohort-800's 10 files.
- full `task42` (baseURL 5221, timeout 180_000): the production
  preview spec; `vite preview` is the full config's third web
  server and the pipeline's dist guard still runs before it.
- a11y / persistence: unchanged configs, already one invocation each.

Dedicated processes retained: none. Causes for the dropped
isolations: the dedicated ports (5219/5220/5221-shared excepted/
53143…53189) existed for concurrent-worktree isolation; the gate
runs sequentially in one workspace (TASK-297 precedent) and no spec
hardcodes a port (verified: ports appear only in header comments).
Single-worker lines are preserved as per-project worker limits —
within-project serialization only; other projects still run
concurrently under the global worker cap, so whole-machine
serialization of the former `--workers=1` lines is not preserved.
Domain kept its tag filter because the sweep found 4 never-run
tests in `scene-instance-placement.spec.ts` without it (3 of them
red standalone). Full's `chromium` project needs no filter: the
sweep proved zero excluded tests in its files. Deleted configs
(23): fake, cohort-tasks, cohort-wide, cohort-800, task42, task269,
task340, task343/345/350/358/362/363/364/365/366/367/369/379/380/382,
tests/task30, tests/task36 (30 → 7 configs on disk; focal runs now
pass the spec file to the cohort config).

Method (declared, same before/after): per-invocation walls
(`date +%s.%N`) around the verbatim `sh` lines of the fake +
cohort stages extracted in order, run sequentially in `frontend/`,
continue-on-error; same machine. Before: a single pass interrupted
by supervision steer at line 14 — lines 1–13 measured (sum
837.145 s, all exit 0), lines 14–56 NOT_RUN (declared, not
estimated). After: a single pass over the 7 new invocations
(install, 5 cohorts, dist guard): install 1.066 s, smoke 123.140 s
exit 0 (74 passed incl. the 35 fake-lane tests), domain 647.449 s
exit 1 (228 passed, 9 failed — below), a11y 30.145 s exit 0
(6 passed), persistence 109.204 s exit 0 (32 passed), dist guard
0.004 s. The full cohort was still running at commit time: no
terminal wall/exit recorded (declared NOT_RUN-complete). Totals
are therefore not directly comparable (before 13/56 lines);
per-process evidence on unchanged cohorts: smoke 127.760 s
(39 tests, own process) → 123.140 s (74 tests incl. fake lane),
a11y 30.809 → 30.145 s, persistence 107.815 → 109.204 s.

Domain merged-run failures (declared, not green): 9 –
runtime-preview-v2 ×7, hierarchy-badges ×1, entity-drag-drop ×1,
all `toBeVisible` "element(s) not found" timeouts. entity-drag-drop
and runtime-preview-v2 were green standalone in before-lines 10–11
minutes earlier (same config semantics/server); machine load
during the after pass was elevated (13–33 vs ~6 before), so these
read as load/parallelism-sensitive in the merged process. The
merged domain cohort is NOT verified green in this pass. Inventory
after: 202/203 specs covered (1 known exclusion), 0 orphans,
configs 7 (1 unreferenced info: `playwright.config.ts`); budget
baseline counts refreshed (method note in the baseline file).
task32-evidence PNGs regenerated by domain runs are run outputs,
restored with `git checkout`, not baselines.

## Rust heavy-target cohort pilot (TASK-395)

Pilot cohort (definition: `tools/pipeline-inventory/rust-cohorts.mjs`):
the six heaviest `crates/editor-bevy/tests` targets by source lines —
`rig_runtime_incremental` (1529 lines), `bsn_roundtrip_corpus`,
`rig_slots`, `kernel_legacy_parity`, `rig_runtime`,
`auto_layer_roundtrip`. Each links the full Bevy stack into a
369–393 MB binary. Grouping keeps one `--test` flag per target in a
single cargo invocation, so every target keeps its own process
(several spawn the `editor-scene-cli`/`-mcp-server`/`-sdk-server`
siblings): isolation is preserved by construction and the suite
inventory is identical before/after (192 Rust targets, 0 orphans).
Merging targets into one binary was not piloted: it would save
~1.9 GB of the 2,292,852,656 B cohort total but breaks per-binary
process isolation and needs its own audit. Playwright `workers: 4`
(`frontend/playwright.domain.config.ts`, TASK-388) is untouched.

Method (declared, same before/after): `CARGO_TARGET_DIR=$PWD/target`,
`bld rust cargo test -p editor-bevy --locked`, ALSA shim exactly as
in the contracts stage (`pkg-config alsa` absent here,
`libasound.so.2` present). Before = six sequential per-target
invocations; after = one invocation with six `--test` flags. Build
invalidation by `touch` on the six sources (touch-build) or by
deleting the linked binaries (relink; Cargo reruns rustc for the
target, identical both sides). Walls via `date +%s.%N`, memory via
`/usr/bin/time -v` Maximum resident set size. Machine load 8–15
across the session (shared machine, declared). Repetitions:
touch-build ×4 pairs (one reversed order), relink ×3 pairs, run ×2
pairs (one reversed). All runs exit 0; cohort run bodies:
51 tests passed (9+12+11+4+10+5).

| Phase | Before (median) | After (median) | Reading |
| --- | --- | --- | --- |
| touch-build (`--no-run`) | 36.7 s (62.068 / 44.041 / 28.138 / 29.276) | 42.7 s (19.065 / 45.849 / 41.281 / 44.104) | ranges overlap; no improvement (19.065 s first after-run is an outlier) |
| relink (rm binary) | 27.702 s (27.702 / 31.315 / 27.392) | 16.854 s (17.010 / 16.609 / 16.854) | −39%, consistent |
| run (steady) | 71.256 s (97.159 first, cold caches) | 62.355–63.613 s | ~−12% steady: saved cargo/bld startups; bodies unchanged (`rig_runtime_incremental` body 44.90 s in the cohort run) |
| disk | 2,292,852,656 B total | identical bytes | grouping changes no artifact |
| memory (max RSS) | 519–759 MB peaks per invocation | 740–760 MB | no material difference |

Paired steady end-to-end (touch-build + run): loop ≈ 99.4–100.5 s
vs cohort ≈ 103.6–106.5 s. The relink-only gain does not survive the
realistic touch-build path (parallel codegen/link of six ~380 MB
binaries contends under the `bld` slice cap).

Decision: **not adopted** as gate wiring (AC2: adopt only
demonstrated improvement). Nothing changes in `pipelines/`: contracts
already runs the whole crate in one invocation
(`cargo test -p editor-bevy --locked`) and focal per-target runs
remain the fast path. The cohort is recorded in
`tools/pipeline-inventory/rust-cohorts.mjs` (prints the exact focal
command) with the measurements above as its evidence.

Quick gate (AC3, stages ≠ gate): warm run of
`bld rust pipelinek run pipelines/ci/quick.pipeline.kts` with
`CARGO_TARGET_DIR=$PWD/target` measured **35.296 s, exit 0,
`Pipeline finished with SUCCESS`** (first warm run of the session,
load 8–12) — a real success but above the ≤15 s warm objective (and
the 30 s operational top in `budget.mjs`); not a steady-state claim.
Cold: **NOT_RUN** in this pass (no fresh-`mktemp` quick run; the
TASK-334 cold legs stand: `editor-model-lib` cold 34.194 s exit 0).
The measured cohort/build/run stages above are not the quick gate.

## Proportional selection by verifiable impact (TASK-399)

Representative task: a one-file Gallery manifest change
(`gallery/platformer-kit.gallery.json`). Before (pre-TASK-399 selector):
the path kind was unknown, so the plan escalated to the full workspace
command (`cargo test --workspace --all-targets --locked`, compile +
execute). After: the corpus target derives its fixtures from the
manifests on disk, so the plan is `gallery_corpus` + inventory.

| Plan | Warm wall | Evidence |
| --- | --- | --- |
| Before (full command) | ≥147.210 s check-only floor (recorded TASK-326 `workspace-check` warm, same `--workspace --all-targets` shape, compile only); `editor-application` suite alone recorded 271.043 s | Direct re-run this session (HEAD `ed9d4cd`, shared target, `bld` caps) was terminated after >660 s without finishing — declared bound, not a completion claim |
| After (corpus focal) | 0.593 s steady warm (first run after target churn 9.384 s); test body 0.06 s, 6 passed | Measured this session, same method (`CARGO_TARGET_DIR=$PWD/target bld rust …`, bash `TIMEFORMAT`) |
| Inventory step (both plans) | 0.418 s | `suite inventory: PASS` |

Selector contract recorded with the measurement: known changes select
affected checks (Gallery corpus; frontend node proofs now executed, not
only typechecked — bundle measured PASS, 131 assertions; crate src adds
direct-dependent `--lib` witnesses derived from Cargo.toml path deps);
uncertain changes (build scripts, benches, frontend manifests/configs,
gate scripts, receipt tooling, >2 crates, unknown/mixed paths) escalate
to the full command with no focal step leaked. A quick receipt is
reported (`valid/stale/incomplete/absent/unparseable/not_checked`, via
the shared `receipt-contract.mjs` rules, TASK-402) but never removes a step:
mandatory gates stay intact and the selector only prints the plan.
Residual limit, declared: downstream behavioral contracts beyond the
curated witnesses are witnessed at compile level (`--lib`) in focal
mode; full behavioral coverage remains the full gate's job.

## Transitive impact, features and capability/Gallery/GUI witnesses (TASK-404)

Successor of TASK-399: the reverse-dependency impact of a crate `src/`
change is no longer direct-only regex over `Cargo.toml`
(`path = "../<crate>"`). `selection.mjs` now builds the graph from
(TASK-425: `cargo metadata` is the single source for test targets,
features and dependencies too — the textual `reverseDependents` and
the `.rs` filename listing were retired with zero remaining consumers,
and any target metadata does not declare escalates to full)
`cargo metadata --format-version 1 --no-deps --offline` (pure
`buildImpactGraph`/`transitiveDependents`/`expandFeatureSet` over the
metadata object; injected in tests) and emits, per changed crate:

- a `--lib` compile witness for every transitive dependent, with the
  BFS distance in the step reason and in the plan's `impact` object
  (direct = 1, transitive-only = ≥2);
- feature resolution: `cfg(feature = ...)` references in the changed
  src files resolved against the crate's declared features (expanding
  `default` and cross-crate features like `gameplay-runtime/bevy2d`).
  Features outside `default` get an own-crate `--features` witness; a
  direct dependent whose edge disables default features and whose own
  `default` does not re-enable the feature cross-crate gets a
  namespaced `--features <crate>/<feature>` witness (validity checked
  with `cargo tree`, then executed, see below);
- capability witnesses (existing targets only): `editor-protocol`
  changes run `capability_inventory` + `capability_passport` + the
  single filtered served-inventory test
  (`scene_cli -- capabilities_command_serves_task171_inventory`);
  `editor-application` changes run that whole `scene_cli` target via
  the proven generic loop;
- Gallery witness: `editor-model`/`editor-protocol`/
  `gameplay-runtime`/`editor-application` changes also run
  `gallery_corpus` (fixtures derived from `gallery/*.gallery.json`);
- GUI functional witness: rendered-UI changes
  (`frontend/src/**/*.tsx`, excluding `*.test.*`) additionally select
  the existing `capabilities-smoke` spec under
  `playwright.smoke.config.ts`; plain `.ts` changes keep the TASK-399
  tsc/lint + node-proof treatment (no browser).

Uncertainty escalates to the full workspace command with no focal step
leaked, now also for: cargo metadata unavailable/malformed, changed
crate absent from the metadata workspace, path dependency leaving the
workspace, undeclared or dangling feature references, feature-gated
changes with transitive-only dependents (`--no-deps` metadata cannot
resolve their feature configuration), missing capability/Gallery/GUI
witness targets, and unreadable changed src files. A valid quick
receipt remains informational only (TASK-399/402 pattern): it never
removes a step. **The selector does not certify**: it only prints the
plan; certification stays with the mandatory quick/contracts/full
gates, which are unchanged by this task (no pipeline touched, no
scheduler created).

Plan-size comparativa (same representative paths, selector before vs
after; no step removed in any case):

| Changed path | Before | After | Added |
| --- | --- | --- | --- |
| `crates/editor-protocol/src/lib.rs` | 8 steps | 11 steps | transitive `editor-semantic-cohort --lib` (distance 2), capability `scene_cli` filtered, `gallery_corpus` |
| `crates/editor-model/src/rig.rs` | 31 steps | 32 steps | `gallery_corpus` |
| `crates/gameplay-runtime/src/runtime.rs` | 10 steps | 12 steps | `gallery_corpus`; feature witness `editor-semantic-cohort --lib --features gameplay-runtime/bevy2d` |
| `crates/editor-storage-web/src/lib.rs` | 4 steps | 6 steps | transitive `editor-bevy --lib` + `editor-semantic-cohort --lib` (distance 2) |
| `crates/editor-application/src/playtest.rs` | 62 steps | 63 steps | feature witness `editor-semantic-cohort --lib --features editor-application/playtest-execution` |
| `frontend/src/App.tsx` | 3 steps | 4 steps | GUI witness `capabilities-smoke` (smoke config) |
| `gallery/platformer-kit.gallery.json` | 2 steps | 2 steps | — (unchanged) |

Execution cost, representative task `crates/editor-protocol/src/lib.rs`
(focal plan executed step by step via the plan's own `bld` commands,
shared warm `$PWD/target`):

| Plan | Wall | Result |
| --- | --- | --- |
| After, first run (binary freshening in shared target) | 88.205 s, 11 steps | all pass (641 tests: 148+6+1+470+3+4+8+1+0+0) |
| Before, steady warm (8 steps, subset of after) | 3.434 s | all pass (634 tests) |
| Delta steps only, steady warm (3 steps) | 1.481 s | `gallery_corpus` 6 passed 0.612 s; `scene_cli` filtered 1 passed 0.568 s; `editor-semantic-cohort --lib` 0 passed 0.300 s |
| After, steady warm (before + delta) | ≈4.915 s | derived sum, declared as such |

The namespaced feature witnesses were executed directly (first-build
walls in the shared target, both exit 0, 0 tests in the cohort lib):
`editor-semantic-cohort --features gameplay-runtime/bevy2d` 59.909 s;
`editor-semantic-cohort --features editor-application/playtest-execution`
16.778 s. The GUI witness was executed as selected (plus
`--reporter=line`): `capabilities-smoke` 21 passed, wall 75.737 s in
the sandbox (own cold vite; not comparable to the warm host-reused
smoke-cohort mean of TASK-332).

Selector tests: `node --test
tools/pipeline-inventory/inventory.test.mjs` — 36 pass, 0 fail
(14 new TASK-404 cases: transitive distance, metadata
unavailable/malformed, path dep outside workspace, undeclared cfg
feature, dangling default expansion, feature-gated + transitive-only,
default-disabled vs cross-enabled feature witnesses, own non-default
feature, capability/Gallery/GUI wiring on the real repo, missing
capability/GUI witnesses, valid-receipt no-omission). NOT_RUN here:
quick/contracts/full gates (unchanged; the contracts
`impact-selection-plan` stage remains print-only), and cold-target
plans (first-run freshening above is the recorded bound).

## Pure semantic cohort widened (TASK-406)

Six pure `editor-application` test targets moved (not copied) to
`crates/editor-semantic-cohort/tests/`: `runtime_delta_roundtrip`,
`apply_back_delta_ops`, `localization_service`,
`builtin_importer_assertions`, `importer_registry`,
`session_domain_ports` — 28 tests exercising payload/port
interpretation only (runtime-delta payloads, localization and
importer registries, session domain ports; imports limited to
`editor-application`/`editor-model`/`serde_json`, no Bevy, no
`CARGO_MANIFEST_DIR` fixtures). They now run with the TASK-392
cohort in the full workspace gate (`cargo test --workspace
--all-targets`) instead of the contracts `editor-application-tests`
stage; the default profile keeps parity (focal replay:
`cargo test -p editor-application --lib --test playtest` — 148 +
17 passed).

Method (same before/after): `bld rust cargo test`, walls via
`date +%s.%N`, memory via `/usr/bin/time -v`, disk via `du -sb` of
a fresh probe target dir per cold run (removed after recording);
warm relink by `touch` on the six sources inside the probe dir.
Machine load 3.3–4.4 at session start (shared machine, declared);
single cold pair + single warm pair (magnitudes are far beyond
noise band, see below).

| Phase | Before (in `editor-application`) | After (in cohort) | Reading |
| --- | --- | --- | --- |
| cold build+run of the group | 199.267 s, 6,166,021,931 B, RSS 603,988 KB | cohort total cold 55.413 s vs 56.403 s before widening (9→37 tests), 1,069,506,252 B (+237 MB over the 832,462,369 B pre-widening cohort), RSS 282,704 KB | group cold cost ≈ 0 marginal s in the pure graph; pure-profile target dir 1.00 GiB vs 5.74 GiB for the group in the app graph |
| warm touch-relink (6 sources) | 11.711 s (six Bevy-linked binaries) | 1.411 s (whole widened cohort, 8 targets) | ~8× faster iteration |
| graph | — | `cargo tree -p editor-semantic-cohort` 123 unique lines before and after (identical diff), 0 Bevy crates | AC1 |

Honest bound: in the shared `$PWD/target` default gate the Bevy
dev-closure is still built for the remaining adapter-coupled
targets, so shared-target disk is unchanged; the demonstrated win
is pure-profile iteration (cold group 199 s → ~0 marginal, warm
relink 11.7 s → 1.4 s) plus six fewer Bevy-linked binaries
compiled/linked by the contracts `editor-application-tests` stage.
Inventory preserved: `inventory.mjs`, `orphans.mjs`,
`budget.mjs --check` all exit 0 before and after (rust targets
194, 0 orphans both sides; targets moved crate, none lost).

Decision: **adopted** (AC2: net improvement demonstrated).

## R24 cost levels mapped to existing cohorts (TASK-666)

TASK-666 (R24-14) assigns the R24 tests to cost levels **without
creating five new budgets**: the levels map onto the cohorts and
stages that already exist, and the only wall tops stay the two in
`budget-baseline.json` (`quickWarmMaxS` 30 s, `galleryCorpusWarmMaxS`
30 s; `QUICK_WARM_BUDGET_S` in `budget.mjs` was verified at 30 s
before measuring, as the card required). The machine-readable form
is `COST_LEVELS` in `tools/pipeline-inventory/budget.mjs`.

| Level | Responsible pipeline + stage(s) | Command (owner) | Budget |
| --- | --- | --- | --- |
| L0 pure model + proofs | `quick.pipeline.kts`: suite-inventory, pipelines-validate, frontend-node-tests, editor-model-lib | `bld rust pipelinek run pipelines/ci/quick.pipeline.kts` | quick warm ≤ 30 s; cold unbounded |
| L1 headless runtime | `contracts.pipeline.kts`: editor-model-tests, workspace-check, editor-application-tests, editor-bevy-tests, gallery-corpus | gallery leg: `bld rust cargo test -p editor-application --test gallery_corpus --locked` | gallery warm ≤ 30 s; rest green/red only |
| L2 offscreen/GPU | `full.pipeline.kts`: rust-workspace (`examples-bevy-harness --ignored`), composition-lab-slow | `bld rust cargo test -p examples-bevy-harness --release --locked -- --ignored` | none; outside quick by construction |
| L3 Playwright UX | `full.pipeline.kts`: playwright-cohort | `bld e2e npx playwright test --config=<cohort>` | none; outside quick by construction |
| L4 release certification | `release.pipeline.kts`: preflight → checksums | `pipelinek run pipelines/release/release.pipeline.kts` | none new; full validation preserved |

R24 anchors: `runtime_inspect627` task644/task645/task647 cases are
L1 (contracts `editor-bevy-tests`); `pickup_cost_measurement`
(TASK-650) is a deliberate manual L1 release bench behind
`#[ignore]` (21st unwired lane, baseline refreshed 20 → 21);
`player_presentation` GPU capture stays L2 (`#[ignore]`d, explicit
run only). GPU/offscreen suites never enter `quick.pipeline.kts`:
the file contains no Playwright, harness or `--ignored` stage.

Measured TASK-666 (TASK-262 method; load 21–35 declared, shared
machine): quick gate 3× warm (`CARGO_TARGET_DIR=$PWD/target`) walls
94.133 s / 384.214 s / 251.195 s and 1× cold (fresh `mktemp` target,
195592780 B, removed after) 106.169 s. Every run ran all four
substantive legs green (editor-model-lib 767 passed each time) and
exited 1 only at `record-quick-receipt` because concurrent sessions
changed `backlog/` mid-run (tree fingerprint mismatch, receipt not
minted): failure-path walls under load, not steady state, so
`quickGate.warmS` records the median (251.195 s) with
`warmWithinBudget=false` — the 30 s top itself is unchanged.
Coverage at baseline `a66a2e3`: specs 282/282, rust 238 targets,
tools 9, node proofs 18, gallery 5, configs 81 (66 unreferenced,
info), provider 16 wired / 0 executed in last gate (receipt state,
informational). Orphan rule re-probed in TASK-666: a temporary
unwired `zz-task666-probe.spec.ts` makes `inventory.mjs`,
`orphans.mjs` and `budget.mjs --check` all exit 1 naming it; probe
removed, trio green again.

## Per-check gate metrics, alternating samples, single aggregator (TASK-727)

TASK-727 (R26-24) adds the measurement record the earlier sections
lacked: until now budget legs and gate runs recorded one wall time
per leg (plus a whole-gate duration derivable from receipt
start/end), with no per-check status/duration/memory, no cold/warm
distribution, and no load/interference evidence — TASK-666's
failure-path walls (94–384 s under load 21–35, receipt refused
because concurrent sessions edited `backlog/` mid-run) are the
cautionary record. Historical single walls above are NOT
re-measured or rewritten by this change.

Contract (`tools/pipeline-receipts/receipt-contract.mjs`):
`checkMetrics[]` entries are `{check, status PASS|FAIL|NOT_RUN,
durationS, memoryMaxRssKb, profile?, coldWarm cold|warm|null,
environment?}`. PASS/FAIL require a measured `durationS` (number
≥ 0); NOT_RUN requires `durationS: null` plus a matching `notRun[]`
entry; a PASS metric must appear in `checks[]` and a FAIL metric
must not; duplicates in one receipt are problems. `memoryMaxRssKb`
is a number only when actually observed and `null` when not (never
fabricated). Metrics are optional for receipt validity (older
receipts carry none) but, when present, `receiptProblems` — hence
every consumer, `backlog-close` included — rejects incoherent
entries by name. `record-receipt.sh` accepts the metrics as an
optional 7th fragment argument, validated before publish like
`checks[]`.

Single aggregator: `aggregateCheckMetrics` in the same contract
module is the only place median/p95/memory semantics live;
`budget.mjs` measures and adapts, it does not re-implement
statistics. Groups are the equivalence boundary — same check,
profile (entry, else run), cold/warm variant, platform/arch never
pool across. Duration/memory statistics cover PASS samples only;
FAIL/NOT_RUN are counted in `statuses`, never hidden and never
pooled into a steady-state distribution. p95 is nearest-rank;
median is the middle value (mean of the two middles when even);
a group with no PASS duration reports `duration: null`. Each
group also carries the TASK-717 semantic-cohort equivalence
(`segments`/`cargoProfile`/`features` from `CHECK_COVERAGE`) when
the registry knows the check — the pure-test cohorts are reused,
not redefined: node proofs stay the TASK-403 quick profile under
the TASK-679 runner, Rust checks stay the TASK-717 registry.

Alternating isolated samples (`budget.mjs`): `--write-baseline
--gate` now measures counterbalanced cold/warm rounds
(`--samples <1..10>`, default 3): order flips each round so drift
cannot favour one variant, every cold sample gets its own fresh
`mktemp` CARGO_TARGET_DIR (removed after), warm uses the prebuilt
`$PWD/target`, and samples run strictly sequentially — measurement
samples never run concurrently with each other. Each sample
records environment (platform/arch/node/git + 1-minute load at
sample start), profile `quick`, variant and exit. Memory comes
from `/usr/bin/time -v` when present (child max RSS), else the
explicit `null`s. The historical baseline fields are kept
(`coldS`/`warmS` = median, `warmWithinBudget` over the median);
`coldP95S`/`warmP95S`, per-variant sample counts and the raw
samples are added alongside. Concurrency is deliberately
unchanged: `DEFAULT_CONCURRENCY` stays 1 (TASK-679) and gate
samples record `concurrency: null` (PipelineK/bld-internal
concurrency is not observable from here) until real runner
evidence justifies revisiting it. The Quick objectives are
unchanged: 30 s warm budget top in `budget.mjs` and the ≤15 s
warm / ≤60 s cold objectives in `quick.pipeline.kts` are not
revised, and nothing here limits verification.

Two adjacent defects fixed in passing, same files/patterns:
`budget.mjs` launched through a symlink silently exited 0 without
checking (the TASK-695 launcher bug; it now compares realpaths via
the shared `isEntrypointMain`), and `record-receipt.sh` minted
`notRun: 1` instead of the fragment array (it assigned the
sentinel key's literal `1`), silently losing NOT_RUN evidence on
freshly minted contracts receipts — both now covered by tests.

Honest bounds for TASK-727: the unit/contract/record suites prove
the orchestration, isolation, aggregation and mint/refusal paths
(injected runner for sample orchestration; a real child process
for the `/usr/bin/time` memory path). A real alternating-sample
distribution of the quick gate was NOT_RUN in this session: the
shared machine ran at load ~20–26 under concurrent workers and
the tree carries foreign WIP, so gate samples would measure
interference (the TASK-666 failure mode), and `--write-baseline`
would bake that dirty tree's counts into the versioned baseline.
`budget-baseline.json` is therefore intentionally untouched;
re-measuring (`--write-baseline --gate --samples N`) belongs to a
clean, isolated supervisor step. PipelineK stage emission of
`checkMetrics` into gate receipts is likewise not wired here
(pipelines are outside this task's candidate scope): the producer
accepts and validates the fragment today, gate stages do not yet
send per-stage durations. Pending inventory item left noted, not
done: `frontend/src/services/override-revert-undo.test.ts`
(TASK-699) is still unpinned — `node-proofs.mjs` carries foreign
TASK-697 WIP in the shared tree, so pinning it here would have
mixed that diff into this change; the pin plus its
`inventory.test.mjs`/baseline refresh stay for the wave-close
step, and `budget.mjs --check` fails on that one orphan until
then (pre-existing, reproduced before and after this change).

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
