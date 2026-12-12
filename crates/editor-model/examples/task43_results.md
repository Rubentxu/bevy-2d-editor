# TASK-43 — Usage-budget validation: measurements vs H0.06/G6 baselines

Date: 2026-12-12 · Branch/base: `task-43-usage-budget` off `3729493`
(origin/main) · Worktree `/tmp/task43-wt`

Harness (all new files; zero `src/` changes, zero `Cargo.toml` changes):

- `frontend/tests/task43-usage-budget.spec.ts` — browser corpus (8 tests,
  `@full` tag; emits `TASK43[<name>] {json}` lines, sanity assertions only,
  no invented numeric budgets).
- `frontend/playwright.task43.config.ts` — dedicated cohort on port 5199
  with env-switchable server (`TASK43_WEB_CMD`), because port 5173 was
  occupied by a sibling worktree's vite server (protected process, left
  untouched). Reuses the existing `perfBudget`-style method but lives
  outside the perf cohort so the spec is runnable in isolation.
- Native reruns reuse `crates/editor-model/examples/task33_bench.rs`
  read-only (no extension needed: TASK-34 CSR changed `current` numbers,
  which is exactly what the rerun prices).

Results-file location: sibling of `task33_results.md` in the same
`examples/` directory, following the TASK-33 pattern for citable
measurement records next to the harness that produced the native half.

## Baseline reconciliation — what H0.06 actually contains

H0.06 is TASK-6 (commit `c754cd1`, revision `12a1d58`, 2026-11-12):
4 corpora × 3 valid passes, p50 + min–max ranges (n=3, so p95≈max),
Fedora 45, Playwright Chromium, **release wasm + vite dev server**,
OPFS local. It contains **measured values but no numeric targets**.

| TASK-43 metric (AC1) | In H0.06? | Actual H0.06 content |
|---|---|---|
| startup / hydrate | Partial | No isolated startup measure. Only composite `reopen` = reload + editor-ready + `load_scene` (empty 1441 ms, sample 1325 ms, 2000-ent 1452 ms). |
| 10k entities | **Absent** | Largest corpus is 2000 entities (`large-2000`). G6 later attempted 10k OPFS prebuild, exceeded the 240 s timeout, and reduced P1 to 1k (1.93 s, soft 8 s / hard 20 s). |
| level tile | **Absent** | No tile corpus in H0.06. G6 P2 (200 cells paint/erase, soft 12 s / hard 25 s) measured 14.59 s / 14.51 s ≈ 73 ms/cell — but see probe below: that path errors 100% of calls. |
| logic graph test | Partial | `create_logic_graph_asset` 628 ms, `open` 0.5 ms (warm body cache), `get` ~0 ms. Reopen-after-reload NOT_RUN (project-level graph persistence is H8). No dispatch-latency corpus. G6 P5 added dispatch: 71 ms mean over 50 (soft 50 / hard 200). |
| graph kernel (TASK-33 path) | Absent | TASK-33 (2026-12-12) later established V=2000/E=5916 kernel numbers with the same seeded corpus reused here: topo `current` 166.4 ms (pre-CSR). TASK-34 (CSR adjacency, `0d1a6b7`) landed after TASK-33. |

Corpus-size reconciliation: roadmap G4 names 10k entities / large tile
level / representative graphs; H0.06 shipped 2000 entities and no tile
corpus; G6 shipped reduced scales (1k / 200 cells / 100 nodes) sized to
prebuild limits. TASK-43 therefore (a) replicates H0.06 corpora exactly
for comparability, and (b) establishes the missing 10k / startup /
repeated-reload numbers now, judged as NO-BASELINE-EXISTS rather than
against invented targets (AC2).

H0.06 qualitative findings carried into this validation:

1. `update_project_metadata` dominated sample-project save (5.6–5.9 s).
2. Async bindings (`save_scene`, …) must be awaited before reload.
3. Graph create (628 ms, catalog-first + OPFS) vs open (0.5 ms, cached).
4. Release wasm bundle 45,011,459 bytes raw.

## Method and environment

- Browser: Playwright bundled Chromium **151.0.7922.34** (Desktop Chrome
  device, headless, `--workers=1`, no CPU/network throttling). Fresh
  browser context per test ⇒ cold OPFS per test; “warm” = reloads inside
  the same context (persisted OPFS + HTTP/wasm caches).
- Profiles (same release wasm binary in both; only JS serving differs):
  - `devserver`: `npx vite --port 5199` (dev JS) + release wasm in
    `frontend/src/wasm` — the H0.06-comparable profile.
  - `production`: `npx tsc && npx vite build` output served by
    `npx vite preview --port 5199` (minified JS). `npm run build` was
    deliberately NOT used: its `build:wasm` step rebuilds the `--dev`
    wasm over the release artifact. `build:check` budgets were still
    evaluated via `scripts/check-bundle-size.mjs` against this dist.
- Wasm: `wasm-pack build --target web --release` (crate `editor-wasm`,
  lib `editor_application`), then manual `wasm-opt -O2` with standard
  feature flags (see Environment findings). Raw unoptimized
  45,128,849 B; optimized shipped 38,795,328 B raw / 10,092.28 KB gzip.
- Timing: in-page `performance.now()` for engine ops and test-side
  `Date.now()` for page-level ops, replicating `baseline-cycle.spec.ts`.
  Percentiles are nearest-rank (spec helper `pct`); n=3 reload samples
  ⇒ p95 = max. Browser runs: devserver ×2, production ×2 (all 8/8 pass,
  ~1.1–1.6 min each). Native: `task33_bench` ×2 (agree within ~3%).
- Machine: Linux (bazzite, kernel 7.3.6), Intel Xeon E5-2682 v4
  @ 2.50 GHz, 64 cores (harness single-threaded; `--workers=1`), Node
  v25.9.0, npm 11.12.1, wasm-pack 0.14.0, binaryen 133. H0.06 ran on a
  different machine (Fedora 45, CPU unrecorded): cross-baseline absolute
  deltas are indicative; same-machine profile deltas and same-method
  replicas are the firm comparisons.

## Native rerun (TASK-33 harness, post TASK-34 CSR adjacency)

Command: `CARGO_TARGET_DIR=/tmp/task43-target bld rust cargo run
--release -p editor-model --example task33_bench` ×2. All 9 correctness
checks PASS both runs; checksums identical to TASK-33 (e.g. topo
2668667000). p50 ms; TASK-33 column = its run 2 (`current` variants).

| case | TASK-33 p50 | TASK-43 run1 | TASK-43 run2 | reading |
|---|---:|---:|---:|---|
| kernel_topo_current | 166.376 | 3.779 | 3.688 | **44–45× faster** (TASK-34 CSR); prototype `precomputed` 0.734/0.705 |
| kernel_in_out_queries_current | 161.519 | 3.754 | 3.652 | 43× faster |
| logic_validation_current_model_parts | 160.927 | 4.754 | 4.892 | 33× faster (kernel-dominated) |
| logic_descendants_current | 83.399 | 3.680 | 3.743 | 22× faster |
| hierarchy_depth10k_linear_find (replica) | 113.298 | 113.712 | 114.418 | unchanged (harness replica; production frontend is indexed since TASK-29) |
| hierarchy_depth10k_indexed (replica) | 0.867 | 0.865 | 0.863 | unchanged |
| tile_paint100k_hashmap_current | 19.953 | 20.918 | 19.346 | within noise |
| tile_lookup100k_hashmap_current | 5.936 | 5.672 | 5.867 | within noise |
| tile_serialize_json100k_current_only | 28.332 | 26.345 | 26.643 | within noise |

Production CSR `current` (3.7 ms) sits ~5× above the harness
`precomputed` prototype (0.71 ms): the quadratic class is gone; the
residual gap is constant-factor (dialect bind/CSR build per query set),
not a budget failure — no numeric budget existed for this path.

## Browser results — production profile (2 runs, agree within ~2%)

Per-run values from `TASK43[…]` lines; H0.06/G6 columns for judgement.

| metric | H0.06 / G6 baseline | production run1 | production run2 | verdict (see below) |
|---|---|---|---|---|
| startup cold goto→ready (fresh context) | none isolated | 1056 ms | 1076 ms | NO-BASELINE-EXISTS → established |
| startup warm reload→ready (n=3) | none isolated | p50 738, p95 752 | p50 726, p95 752 | NO-BASELINE-EXISTS → established |
| empty: create 10 / edit / playRT | 5.2 / 0.6 / 382 | 6.6 / 0.5 / 385 | 7.3 / 0.4 / 370 | PASS (noise band) |
| empty: save / composite reopen | 795 / 1441 | 758 / 970 | 776 / 968 | PASS (−33% reopen) |
| platformer: mount OPFS sample | 5268 (range 5130–5619) | 4932 | 5004 | PASS |
| platformer: reopen / save | 1325 / 5779 | 882 / 841 | 897 / 824 | PASS — save **−86%** vs H0.06 finding 1 |
| large-2000: load / edit / save / reopen | 5.2 / 4.7 / 1644 / 1452 | 4.7 / 6.4 / 831 / 1012 | 5.0 / 6.7 / 823 / 1003 | PASS (−31..−50% save/reopen) |
| 10k: load_scene_json (1st / warm) | none (max 2000) | 21.7 / 10.9 | 17.2 / 11.7 | NO-BASELINE-EXISTS → established |
| 10k: snapshot / rename edit | none | 6.8 / 9.7 | 7.1 / 9.3 | NO-BASELINE-EXISTS → established |
| 10k: OPFS save / reopen (count=10000) | none; G6 10k prebuild >240 s timeout | 1188 / 1176 | 1187 / 1139 | NO-BASELINE-EXISTS → established |
| 10k hierarchy depth replica: legacy linear / indexed | TASK-33 browser 98.8 / 1.8 | 79.3 / 1.8 | 91.6 / 1.7 | PASS (indexed = production class, TASK-29) |
| tile 200 cells paint / erase (error path, 0 ok / 200 err) | G6 14590 / 14510 (73 / 72.5 ms-per-cell) | 10136 / 10154 (50.7 / 50.8) | 10248 / 10336 (51.2 / 51.7) | FAIL-needs-slice (corpus validity, see probe) |
| logic graph create / open / get | 628 / 0.5 / ~0 | 579 / 0.6 / 0 | 617 / 0.7 / 0 | PASS |
| logic dispatch 100-node, 50 samples | G6 mean 71 (soft 50 / hard 200) | mean 51.1, p50 50, p95 55 | mean 51.0, p50 51, p95 55 | PASS (within G6 hard; at soft edge) |
| OPFS reload×3 ready (n=3) + spot-check | none for repetition | p50 534, p95 564; 3/3 count+rename OK | p50 537, p95 578; 3/3 OK | PASS correctness; timing established |

## Browser results — devserver profile (H0.06-comparable, 2 runs)

Same-method replicas on this machine; startup noisier (±30%) than
production. Key deltas vs H0.06: empty save 892/813 (795), reopen
1531/1339 (1441) — within ±12%; platformer save **980/854 vs 5779**
(−83..−85%, both runs: H0.06 finding 1 no longer reproduces);
large-2000 save 1899/1666 (1644), reopen 1605/1290 (1452). 10k save
5739/5301 ms `done` (vs production 1188 ms — consistent ~4.5× profile
delta in both production runs; suspected dev-mode JS glue/React cost
around the save call, inferred not proven, since the wasm binary is
identical), reopen 4900/1598 ms (n=1 per run: wide variance, reported
as-is). Tile error-path: paint 13812/11010 ms (69.1/55.1 ms-per-cell),
erase 11519/11037 (57.6/55.2) — consistent with G6’s 73/72.5.
Logic create 634/632, dispatch mean 66.6/52.8 (p95 92/67). Cold startup
3087/2315 ms, warm p50 1165/1683 ms. OPFS reload×3: 3/3 correct both
runs (ready p50 1184/819 ms). Hierarchy replicas: linear 91.9/86.5 ms,
indexed 1.8/1.7 ms (checksum 62721 every run, matching TASK-33).

## Tile probe — why the tile corpus measures the error path

Throwaway probe (`/tmp/task43-tileprobe.mjs`, real Chromium against the
dev server) established, in order:

1. `create_scene_asset("probe-tile","actor")` returns an `asset_id`.
2. `paint_tile(asset_id, …)` and `erase_tile(asset_id, …)` throw
   **`Scene asset not found`** — also after `open_scene_asset(asset_id)`
   succeeds. `crates/editor-bevy/src/wasm_tile.rs` resolves the asset
   body cache (`with_asset_body_cache`) by key; the cache is keyed by
   logical path when the asset is opened.
3. `paint_tile("probe-tile", "ground", …)` (logical path) advances to
   **`paint_tile failed: layer not found: ground`** — the created
   document (`entities: []`, no layers) has no tile layer.
   `SceneAssetDocument.layers: Vec<LevelLayer>`
   (`crates/editor-model/src/scene_asset.rs`) is empty for a fresh asset.

So G6 P2 and this TASK-43 replica both time **bridge + lookup failure**
(~51 ms/cell production, ~55–69 ms/cell devserver), not successful
paints. Successful-paint browser cost is NOT_RUN (needs a seeded
document with a real `LevelLayer`). Native in-memory paint remains
cheap (TASK-33 rerun: ~20 ms per 100k cells ≈ 0.2 ms/cell); note
`wasm_tile.rs` additionally serializes the **whole document to JSON on
every paint call** (`serde_json::to_string(&doc)` → `set_asset_document_wasm`),
an O(document) per-paint cost the valid corpus will price. G6 P2’s
“73 ms/cell through the bridge” baseline is therefore an error-path
figure and must not be quoted as paint cost.

## Bundle (production dist, `check-bundle-size.mjs` exit 0)

| artifact | measured | budget | verdict |
|---|---:|---:|---|
| initial JS (`index-*.js`) | 144.51 KB gzip | 380 KB | PASS |
| total JS | 385.47 KB gzip | 800 KB | PASS |
| WASM (release, optimized) | 9.86 MB gzip (10,092.28 KB) | 25 MB | PASS |
| WASM raw unoptimized (pre-`wasm-opt`) | 45,128,849 B | H0.06: 45,011,459 B | PASS (+0.26%, essentially flat) |

Caveat: the check script’s budgets were written for the `--dev` wasm
produced by `npm run build:wasm`; the dist measured here carries the
**release** wasm (38,795,328 B raw after `wasm-opt -O2`). Both readings
pass with wide margin; the script was run against this dist directly
(`npx tsc && npx vite build`, then `node scripts/check-bundle-size.mjs`).

## AC verdicts

- **AC1 (compare startup/hydrate, 10k, tile, graph vs H0.06):** done
  with the reconciliation above. Startup and 10k had **no H0.06 baseline**
  (startup only inside composite reopen; entities capped at 2000) —
  verdict **NO-BASELINE-EXISTS**, now established (production: cold
  ~1.06 s, warm p50 ~0.73 s; 10k load ~17–22 ms, save+reopen ~1.2 s
  each). Tile had no H0.06 baseline either; the G6 baseline that does
  exist measures the error path (probe) — verdict **FAIL-needs-slice**
  for corpus validity, not speed. Graph: **PASS** everywhere (H0.06
  create/open replicated within noise in both profiles; G6 dispatch
  mean 51 ms production vs 71 ms baseline; native kernel 33–45× faster
  than TASK-33 after TASK-34). No metric is **REGRESSED** beyond
  cross-machine noise: the only H0.06 values exceeded are 5 ms-scale
  ops (create 6.6–8.7 vs 5.2 ms; +1.4–3.5 ms absolute) on a different
  machine than H0.06’s — indistinguishable from noise, recorded as such
  rather than claimed as regression. H0.06 finding 1 (sample save
  5779 ms dominated by `update_project_metadata`) **no longer
  reproduces** (824–980 ms across all four runs): closed by evidence.
- **AC2 (p95/failures/environment, no invented targets):** recorded
  above per metric. Failures observed: zero spec failures in 4 browser
  runs (32/32 tests pass); tile probe errors are the corpus finding;
  environment deviations (port, wasm-opt) documented below.
- **AC3 (failing metric → corrective slice):** one FAIL (tile corpus).
  Slice **TASK-43-S1 “tile corpus with a real level”**: seed a
  `SceneAssetDocument` with a `LevelLayer` (layers field,
  `crates/editor-model/src/scene_asset.rs`) through the asset store,
  open it by logical path, and paint/erase 200 cells successfully in
  `frontend/tests/perf-tile-level.spec.ts` (and the TASK-43 tile test),
  counting ok/err ≠ 0. Suspected cause (evidence above): fresh assets
  have `layers: []` and the body cache keys by logical path, so the
  corpus never reached a paint. Expected gain: first valid per-cell
  paint baseline; the follow-on optimization target is then visible —
  `crates/editor-bevy/src/wasm_tile.rs` serializes the full document
  per paint call, which a valid corpus can price against document size.
  No other metric fails, so no other slice is opened by AC3. Optional
  observational follow-up (not AC3-blocking): full React render cost of
  a 10k-row hierarchy panel (algorithm floor is 1.7–1.8 ms via the
  TASK-29 index; DOM/reconciliation cost unmeasured).

## Reproduction (exact commands)

```bash
cd /tmp/task43-wt/frontend && npm ci
# native (read-only TASK-33 harness), twice:
CARGO_TARGET_DIR=/tmp/task43-target bld rust cargo run --release -p editor-model --example task33_bench
# release wasm (see env finding for the wasm-opt step):
CARGO_TARGET_DIR=/tmp/task43-target-wasm bld rust wasm-pack build --target web --release --out-dir ../../frontend/src/wasm  # from crates/editor-wasm
# browser, devserver profile (H0.06-comparable), twice:
TASK43_PROFILE=devserver npx playwright test --config=playwright.task43.config.ts --workers=1
# browser, production profile, twice:
npx tsc && npx vite build && node scripts/check-bundle-size.mjs
TASK43_PROFILE=production TASK43_WEB_CMD="npx vite preview --port 5199 --strictPort" \
  npx playwright test --config=playwright.task43.config.ts --workers=1
```

## Files changed (all new; no commit made)

- `frontend/tests/task43-usage-budget.spec.ts` — 8-test browser corpus.
- `frontend/playwright.task43.config.ts` — dedicated 5199 cohort config.
- `crates/editor-model/examples/task43_results.md` — this file.
- Build artifacts only elsewhere (all gitignored): `frontend/node_modules/`,
  `frontend/src/wasm/`, `frontend/dist/`, `/tmp/task43-target*`,
  `/tmp/task43-*.txt`, `/tmp/task43-tileprobe.mjs`.

## Residuals / NOT_RUN / environment findings

- NOT_RUN: G6 P3 (multi-level switch), P4 (asset catalog), P6 (source
  listing) exact replicas — superseded for scale purposes by the 10k
  corpus here, but their G6 budgets were not re-judged. Successful tile
  paint cost (corpus gap above). Full 10k-row React panel render.
  Pure `--dev` wasm browser profile (H0.06 itself used release wasm;
  rebuilding `--dev` would only measure a non-comparable profile).
  Throttled/mobile CPU profiles. editor-bevy port/controller validation
  isolated timing (subsumed by end-to-end logic dispatch numbers).
- Environment findings (this machine, not product defects claimed):
  port 5173 held by a sibling worktree server (worked around with the
  dedicated 5199 config; nothing killed); `wasm-pack build --release`
  fails at the `wasm-opt` step here — asdf shim has no binaryen version
  selected, and binaryen 133’s validator rejects `i64.trunc_sat` without
  `--enable-nontrapping-float-to-int`. Workaround used: manual
  `wasm-opt -O2` with standard feature flags
  (`--enable-nontrapping-float-to-int --enable-bulk-memory --enable-sign-ext
  --enable-mutable-globals --enable-threads`) writing the same artifact
  `wasm-pack` would produce. Pinning binaryen (or `wasm-opt = false` +
  CI-side optimization) is a tooling follow-up, out of TASK-43 scope.
- Variance honesty: production runs agree within ~2% on timed ops;
  devserver startup varies ±30% run-to-run; 10k reopen devserver has
  n=1 per run (4900 vs 1598 ms) — ranges quoted, not hidden. Browser
  numbers are single-machine (Xeon E5-2682 v4); H0.06 comparability is
  by method replica, machine differs.
