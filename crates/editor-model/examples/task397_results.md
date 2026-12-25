# TASK-397 — Canonicalization optimization without changing identity: measurements and decision

Date: 2026-12-25 · Base: `581176f` (pre-change production code)
Harness: `crates/editor-model/examples/task397_bench.rs`
Run: `CARGO_TARGET_DIR=$PWD/target bld rust cargo run --release -p editor-model --example task397_bench`

## Question

`crates/editor-model/src/revision.rs` computed a payload revision as
`to_vec -> from_slice(Value) -> canonicalize (clone whole tree, sorting
keys) -> to_vec -> SHA-256` (typed), and `canonicalize -> to_vec ->
SHA-256` (already a `Value`). Could the clone + second serialization be
removed without changing any revision (CAS identities, persisted
receipts, failure sentinels)?

## Variants priced

| Variant | Typed path | Value path | Verdict |
|---|---|---|---|
| `current` | `to_vec` → parse → clone+sort → `to_vec` | clone+sort → `to_vec` | baseline |
| `alt_writer` / `alt_tovec` | `serde_json::to_value(...)` first | writer / `to_vec` on the `&Value` | **rejected for typed** (see root cause); priced only |
| `alt_parse_writer` (adopted) | `to_vec` → parse (unchanged) → streaming writer | streaming writer on the `&Value` | **adopted** |

The writer streams compact canonical JSON directly into SHA-256,
sorting object keys by reference (fast path when keys are already
non-decreasing, as with serde_json's default BTreeMap; sorted-by-
reference fallback otherwise). Leaf strings/numbers are encoded by
serde_json itself (`to_writer` on the leaf), so their bytes match
`to_vec` of the sorted value by construction.

## Root cause: why `to_value` must not replace serialize+parse

Run 1 corpus check FAILED for both `to_value` variants on rig state,
and only there:

```
CORPUS rig_template_biped FAIL hash=5225ae04…  (prod/current)
  alt_writer=5ec840e0… alt_tovec=5ec840e0…
DIFF rig_current_vs_to_value first_diff_at=169 len_a=21328 len_b=24354
  A_context="max_rel_rad":0.8        (serialize+parse)
  B_context="max_rel_rad":0.800000011920929   (to_value)
DIFF f32_0.1_to_vec_vs_to_value … A=0.1  B=0.10000000149011612
```

serde_json's text serializer formats `f32` with f32 (ryu) precision,
but its `Value` serializer widens `f32` to `f64`, producing different
number bytes and therefore different revisions for every aggregate
carrying `f32` fields (rig state). Adopting `to_value` would silently
change CAS identities — exactly what AC #1 forbids. The adopted
variant keeps serialize+parse byte-identical (including its error
messages, hence the TASK-337 failure sentinels) and removes only the
clone tree and the second `to_vec`.

## Method

- Release build via `bld rust cargo run --release` (opt-level 3).
- Warmup discarded; 9 samples per case; median reported; wall time via
  `std::time::Instant`; allocations counted with a std-only
  `#[global_allocator]` wrapper (same pattern as `task33_bench.rs`).
- Two pre-adoption runs (plain sort-by-reference writer, then the
  sorted-fast-path writer) agreed on ordering and ratios within ~10%
  on the noisy large cases; the table below is the fast-path run.
  A post-adoption run re-checked corpus identity (below).
- Corpus is deterministic in-code: numbers (`1` vs `1.0`, `-0.0`,
  `u64::MAX`, `i64::MIN`, subnormal `5e-324`, `0.1`, `1e100`,
  precision), string escapes/unicode/control chars, nested unsorted
  objects, typed aggregates in declaration order, NaN/±∞, a large
  nested value (28,409 canonical bytes), a 2,000-number array
  (14,878 bytes), generator-style params (1,013 bytes), the default
  scene document, biped rig state (21,328 canonical bytes), and the
  failure sentinels for failing serializers (`boom-a`, `boom-b`,
  unsupported `u128`). The harness **exits nonzero on any required
  mismatch before timing** and asserts the copied `current` logic
  equals the real production entry points.

## Corpus identity (AC #1): identical before/after

Required checks (prod == pre-change logic == adopted writer): **29
PASS, 0 FAIL**, including every literal below. The same literals are
pinned in `crates/editor-model/tests/revision.rs`
(`task397_corpus_hashes_match_pre_optimization_literals`, captured
from the pre-change implementation):

| Case | Revision (before = after) |
|---|---|
| `1` | `6b86b273ff34fce19d6b804eff5a3f5747ada4eaa22f1d49c01e52ddb7875b4b` |
| `1.0` | `d0ff5974b6aa52cf562bea5921840c032a860a91a3512f7fe8f768f6bbe005f6` |
| `-0.0` | `c26617c7ccbcaa6631b45d851b8cf56e21d2ca624bdb1193afdbd4b560702cec` |
| `u64::MAX` | `2cdb26265b4dc65e3b44d694f121fd6de99b9e4b8ae7f08d84bfa9537635ae43` |
| `i64::MIN` | `85386477f3af47e4a0b308ee3b3a688df16e8b2228105dd7d4dcd42a9807cb78` |
| `5e-324` | `c46e7ca1be4c8734f373a56530787288fa2058d73d07855e9247e949f811a42a` |
| string escapes/unicode | `72ee0924b7ccbe777af9c34febd81675056bab707583216f062ac65e6f0d73a9` |
| nested unsorted | `76cb9be55828713a5162c6f7d65c6828f2d297194c54de2e58990b8cd559edbf` |
| typed number cases | `cf40cf19b298373fc159bb362e91dfb8ce11c61c8edb79672a14a27426095747` |
| NaN/±∞ typed | `e634a3b2cc6fb02b639501436dbb829540146e031d0c1a4029b00e57162e488e` |
| large nested value | `b4b7884c969884e07849142667502aef1d551894479035fd640c541459984772` |
| numbers array | `e6fb7a5b10181d5f4e088d22a35402e69624b09df8045639135b492dc541a1d5` |
| scene document (default) | `0ed7294fb3a2adfc73f9527cffc1a755d9caf765bb13ec649a541a8b765400b8` |
| rig template (biped) | `5225ae040b151c908abf6ec55b02581bf6416d50ef4bc7d11858a38ce5f127c6` |
| sentinel `boom-a` | `5d3b5717a7bd865696d30ddedb716ecaa5362ec2f1853d076c382f3520baf6e7` |
| sentinel `boom-b` | `7f27edf9194e5aad09683a1c0b21c7b951ec80d10bfc817597851158d69cc58b` |
| sentinel `u128` unsupported | `7902699be42c8a8e46fbbb4501726517e86b22c56a189f7625a6da49081b2451` |

The rejected `to_value` variants would have given rig state
`5ec840e057d35b31fe3749361ef9ff1c1e288fc89a38a4837fc89e07207a08ed`
instead of `5225ae04…`. No CAS rule, storage format, or corpus entry
was changed.

## Measurements (pre-adoption, median; adopted variant vs current)

| Case | Current µs/call | Adopted µs/call | Speedup | Alloc bytes/call: before → after |
|---|---|---|---|---|
| typed small (reverse-alpha) | 3.926 | 3.595 (`alt_parse_writer`) | 1.09× | 4210 → 2213 |
| typed numbers | 4.344 | 3.707 | 1.17× | 2368 → 1152 |
| value large nested (28 KB) | 571.354 | 345.844 (`alt_writer`) | **1.65×** | 466786 → 64 |
| value numbers array (2000) | 159.804 | 153.975 | 1.04× | 96704 → 64 |
| value generator params | 23.574 | 12.214 | **1.93×** | 11396 → 64 |
| typed scene document | 1.860 | 1.614 | 1.15× | 1708 → 854 |
| typed rig template (21 KB) | 854.277 | 672.324 | **1.27×** | 917656 → 444980 |

Notes:

- The typed path keeps serialize+parse (identity requirement), so its
  gains are bounded by the removed clone+re-serialize stage: +9…27%
  time, −47…51% allocated bytes, no measured regression.
- The `Value` path removes the whole clone: +65…93% time on
  object-heavy payloads and −99.99% allocated bytes (only the hex
  digest string remains). The numbers-only array is time-neutral
  (+4%; SHA-256 and number formatting dominate) but still −99.9%
  allocated bytes.
- Rejected variants priced for reference: `to_value` writer rig
  523.6 µs (1.63×) and bare-`to_vec` rig 428.5 µs (1.99×) — both
  diverge on rig hashes (above). Bare `to_vec(&Value)` is also
  faster on the Value path (e.g. large value 243 µs, 2.35×) but is
  only correct while `preserve_order` stays disabled workspace-wide;
  the adopted writer makes no such feature assumption.

## Decision (AC #2)

**Adopt `alt_parse_writer`** in `crates/editor-model/src/revision.rs`:
`try_revision_of_json` keeps `to_vec` + parse and delegates to
`try_revision_of_json_value`, which streams canonical bytes into the
hasher; the `canonicalize` clone helper is deleted. Benefit is clear
on the representative object-heavy cases (large value 1.65×, generator
params 1.93×, rig aggregate 1.27×) with large allocation reductions
everywhere and no measured regression; the corpus above is
bit-identical, numbers and failure sentinels included.

## Verification performed

- `cargo test -p editor-model --test revision`: 10/10 pass (9
  pre-existing + the new literal-corpus test) — via `bld`.
- `cargo test -p editor-model`: full crate suite passes.
- Consumer spot-check `cargo test -p editor-application --test
  generators --test rig_templates --test rig_service`: pass
  (25 passed, 5 ignored).
- Bench re-run after adoption: corpus required checks still ALL PASS
  (29/29; production hashes unchanged, rig `5225ae04…`), and the
  production `current` rows now show the adopted allocator profile
  (e.g. large value 1 alloc / 64 bytes per call).
- `rustfmt` clean on touched files; clippy clean on touched files.

## Not verified

- The unsorted-keys fallback (sort references) is unreachable with
  this workspace's serde_json configuration (BTreeMap iterates
  sorted); it mirrors the previous writer logic but is only
  exercised if `preserve_order` is ever enabled downstream.
- No workspace-wide T4/pipeline run was executed for this optional
  task (incremental verification only, per project policy); absolute
  µs figures are machine-relative — ratios and allocation counts are
  the transportable findings.
