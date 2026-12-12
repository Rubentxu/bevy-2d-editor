# TASK-33 — Discriminating benchmarks: results, method, verdicts

Date: 2026-12-12T14:22Z · Branch/base: `task-33-benchmarks` off `042affa` (worktree `/tmp/task33-wt`)
Harness: `crates/editor-model/examples/task33_bench.rs` (new file; zero `src/` changes, zero `Cargo.toml` changes)
Browser probe: `crates/editor-model/examples/task33_browser_probe.mjs`

## Method

- **Why no Criterion:** no workspace `Cargo.toml` declares Criterion (checked all
  crates). A std-only harness avoids any dependency/lockfile change in a crate
  another worker (TASK-24) is actively editing, and is sufficient to discriminate
  variants by >100x on the paths that matter. Criterion's statistical machinery
  would not change any verdict below.
- **Timing:** `std::time::Instant`, warmup reps discarded, then a fixed sample
  count per case (5–15). p50/p95 are nearest-rank percentiles over samples.
  Two consecutive full runs agreed within ~5% on every row.
- **Allocs:** a `#[global_allocator]` counting wrapper inside the example binary
  (std-only). "allocs p50" = median allocation calls during the timed closure;
  "alloc bytes p50" = median cumulative allocated bytes (includes freed).
- **Corpus (seeded in-code, no data files):** SplitMix64 PRNG, fixed seeds
  `dag=0x33da6001`, `hier=0x33da6002`, `tile=0x33da6003`.
  - Logic DAG: V=2000 nodes (layer width 25), E=5916 edges (chain + seeded
    forward edges). Real logic graphs today are far smaller; this stresses the
    asymptotic class, not a claimed production size.
  - Hierarchy: N=10,000 entities, branching=4 (max depth 7), plus a depth-1000
    chain at N=1,000 as the pathological shape. Data mirrors the frontend
    `HierarchyPanel` shape (`id`/`parent`) via Rust `SceneDocument`.
  - Tiles: 400×250 = 100,000 cells, seeded paint order; sparse variant paints 1%.
- **Machine caveat:** Intel Xeon E5-2682 v4 @ 2.50 GHz, 64 cores (harness is
  single-threaded), release profile (opt-level 3, thin LTO from the global
  cargo config). Absolute ms are machine-relative; ratios and scaling class
  are the transportable findings.
- **Variant agreement:** every variant pair asserts an identical checksum
  (and the topo current output is validated as a true topological order)
  before timing. All 9 checks PASS in both runs.

## Characterization (from the code, before measuring)

- `Graph` dialects (`LogicGraphDialect`, `SceneAssetDialect`, …) implement
  `outgoing`/`incoming` by scanning **all** edges on every call and cloning the
  node's id `String` per call; results are `Box<dyn Iterator>`.
  `topological_sort` calls `incoming` once per node plus `outgoing` per pop:
  **O(V·E)**. `descendants`/`ancestors` use `BTreeSet` visited sets.
- Production logic validation (`validate_logic_graph`, editor-bevy — TASK-24
  owns its move) = `find_duplicate_node_id` + `find_dangling_edge_nodes`
  (editor-model) + port-type/controller registry checks (editor-bevy, linear
  HashMap lookups, characterized not measured) + cycle check via
  `Query::has_cycle` → `topological_sort` over `LogicGraphDialect`.
  The cycle check is therefore the validation bottleneck by construction.
- Frontend `HierarchyPanel.entityDepth` walks the parent chain resolving each
  parent with `allEntities.find(...)` — O(N) scan per ancestor step, executed
  per entity per render.
- `TileLayer` is a sparse `HashMap<TileCoord, TileRef>`; paint/get/erase are
  O(1) expected. The plausible alternative is a dense `Vec<Option<TileRef>>`
  over fixed grid dimensions (a storage-format change).

## Native results (run 2 of 2; run 1 agreed within ~5%)

| case | p50 ms | p95 ms | min ms | samples | allocs p50 | alloc bytes p50 |
|---|---|---|---|---|---|---|
| kernel_topo_current | 166.376 | 166.664 | 166.253 | 9 | 8189 | 332144 |
| kernel_topo_precomputed_adjacency | 0.712 | 0.720 | 0.702 | 15 | 4004 | 259184 |
| kernel_in_out_queries_current | 161.519 | 162.682 | 161.142 | 9 | 8186 | 308128 |
| kernel_in_out_queries_precomputed | 0.695 | 0.719 | 0.686 | 15 | 4002 | 243168 |
| hierarchy_depth10k_linear_find | 113.298 | 113.613 | 112.458 | 5 | 0 | 0 |
| hierarchy_depth10k_indexed | 0.867 | 0.892 | 0.860 | 15 | 2 | 569616 |
| hierarchy_chain1k_linear_find | 797.118 | 799.674 | 781.832 | 5 | 0 | 0 |
| hierarchy_chain1k_indexed | 1.296 | 1.303 | 1.295 | 15 | 2 | 67216 |
| logic_validation_current_model_parts | 160.927 | 166.699 | 158.276 | 9 | 12710 | 614016 |
| logic_validation_single_pass | 0.627 | 0.661 | 0.609 | 15 | 2003 | 198416 |
| logic_descendants_current | 83.399 | 86.086 | 82.365 | 9 | 4478 | 237480 |
| logic_descendants_precomputed | 0.748 | 0.784 | 0.741 | 15 | 4010 | 247200 |
| tile_paint100k_hashmap_current | 19.953 | 24.481 | 17.469 | 11 | 100019 | 11548020 |
| tile_paint100k_dense_vec | 8.376 | 9.336 | 8.071 | 11 | 100001 | 4000000 |
| tile_lookup100k_hashmap_current | 5.936 | 6.286 | 5.629 | 15 | 0 | 0 |
| tile_lookup100k_dense_vec | 0.439 | 0.500 | 0.417 | 15 | 0 | 0 |
| tile_lookup_all_sparse1pct_hashmap | 2.471 | 2.677 | 2.462 | 15 | 0 | 0 |
| tile_lookup_all_sparse1pct_dense_vec | 0.302 | 0.311 | 0.301 | 15 | 0 | 0 |
| tile_serialize_json100k_current_only | 28.332 | 30.553 | 27.951 | 7 | 100017 | 17577088 |

Ratios (current ÷ alternative, p50): topo 234x · in/out queries 232x ·
hierarchy 10k 131x · hierarchy chain1k 615x · validation 257x ·
descendants 111x · tile paint 2.4x · tile lookup full 13.5x · tile lookup
sparse 8.2x. Tile footprints: HashMap capacity 114688 entries at 100k tiles;
dense vec 100000 × 32 B = 3.2 MB always allocated, independent of density.

Note on alternative allocs: the precomputed prototype builds `Vec<Vec<_>>`
(2,000 inner vecs ≈ 4,004 allocs). A flat CSR layout would cut that to a
handful of allocations; the prototype already wins 234x on time despite it.

## Browser evidence (real Chromium, Playwright trace)

Environment supported it: `npm ci` in the worktree, `wasm-pack build --target
web --dev` (4m11s, private `CARGO_TARGET_DIR=/tmp/task33-target-wasm`),
Playwright launching the cached Chromium build (HeadlessChrome 159.0.0.0),
vite dev server from the worktree on :5199. The probe executes the frontend's
exact `entityDepth` algorithm (and the indexed alternative) in page context
over generated 10k/chain-1k hierarchies; a Playwright trace was recorded to
`/tmp/task33-trace.zip` (112 KB, this machine only).

| browser case | p50 ms | reps | checksum |
|---|---|---|---|
| hier10k_linear (frontend algorithm) | 98.8 | 5 | 62721 |
| hier10k_indexed | 1.8 | 15 | 62721 |
| chain1k_linear | 1189.9 | 3 | 499500 |
| chain1k_indexed | 3.4 | 15 | 499500 |

Browser/native agree (98.8 ms JS vs 113.3 ms Rust port for the 10k linear
case; ratios 55x browser / 131x native). Caveat: this measures the depth
algorithm in page context, not full React render — rendering 10k rows would
add DOM/reconciliation cost on top, so the browser figure is a floor for the
per-render hierarchy cost, not the whole frame.

Reproduce: `node crates/editor-model/examples/task33_browser_probe.mjs`
(adjust absolute paths to the checkout; needs `npm ci` + the wasm build above).

## AC3 verdicts (per path)

1. **GraphKernel topo + incoming/outgoing — OPTIMIZE-LATER (seed TASK-34).**
   Genuinely quadratic today (166 ms @ V=2000/E=5916; ~1–2 ms at V=200).
   Caching adjacency at dialect bind time removes the whole class (234x).
   Not urgent at today's graph sizes, but it is the root cause under paths
   1, 3 and also `descendants` (111x). One-line wastes reported, not fixed:
   per-call `NodeId` String clone in dialect scans; `BTreeSet` visited in
   BFS where `Vec<bool>` suffices.
2. **Hierarchy depth (frontend) — OPTIMIZE-LATER (seed TASK-34/35, frontend).**
   98.8 ms per all-entity depth pass in real Chromium at 10k entities blows a
   frame budget on every render; indexed variant is 1.8 ms. Small fix shape
   (build the id map once per entities change). Chain shapes are catastrophic
   (1.19 s @1k) but unrealistic; the balanced-10k case alone justifies it.
3. **Logic graph validation — OPTIMIZE-LATER via (1), no separate rewrite.**
   Current model parts 161 ms are dominated by the kernel cycle check;
   single-pass alternative is 0.63 ms. Fixing dialect adjacency collapses
   validation to the same class without restructuring `validate_logic_graph`.
   Reported waste: `find_dangling_edge_nodes` does a linear `Vec::contains`
   per dangling edge (quadratic only when many distinct ids dangle; clean
   graphs unaffected). Port/controller registry checks are linear and not
   the bottleneck.
4. **Tile level operations — KEEP_AS_IS.** Paint 20 ms / lookup 5.9 ms per
   100k cells is a one-off-scale cost (edits are incremental paint/erase,
   O(1) in the HashMap). Dense wins 2.4–13x on time but permanently allocates
   W×H×32 B (3.2 MB @100k cells) even at 1% density and changes the storage
   format; benefit does not justify it at current level sizes (default grid
   50×50). JSON serialize 28 ms @100k is a save-path one-off; no alternative
   exists without a format change. Revisit only if dense full-coverage
   levels ≫100k cells become common.
5. **Tile serialize — KEEP_AS_IS** (see 4; measured current-only, honestly).

## Reproduction

```bash
cd /tmp/task33-wt
CARGO_TARGET_DIR=/tmp/task33-target bld rust cargo run --release -p editor-model --example task33_bench
CARGO_TARGET_DIR=/tmp/task33-target bld rust cargo test --release -p editor-model   # 382 passed + 1 doctest passed, 2 doctests ignored (pre-existing)
```

## Files changed (all new; no commit made)

- `crates/editor-model/examples/task33_bench.rs` — corpus generators + harness + variants.
- `crates/editor-model/examples/task33_results.md` — this file.
- `crates/editor-model/examples/task33_browser_probe.mjs` — Playwright probe.
- Build artifacts only elsewhere: `frontend/node_modules/`, `frontend/src/wasm/`
  (both gitignored), `/tmp/task33-target*`, `/tmp/task33-trace.zip`, `/tmp/task33-run*.txt`.

## Residuals / NOT_RUN

- Browser trace: RUN (above). NOT_RUN: full React render of a 10k-row
  HierarchyPanel (would add DOM cost; the algorithm floor already decides (2)).
  Logic-graph execution inside the editor UI was not traced in-browser; the
  native kernel numbers cover the same code path the browser would run via WASM.
- editor-bevy port-type/controller validation checks: characterized from
  source, not measured (would require a bench inside editor-bevy, which
  TASK-24 owns this round). They are linear; if TASK-34 fixes the kernel,
  they become the residual validation cost and can be spot-checked then.
- Example-directory `#[global_allocator]` counts only its own binary; if this
  harness is promoted to Criterion later, keep the corpus/seeds as-is.
