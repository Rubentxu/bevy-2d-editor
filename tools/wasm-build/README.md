# wasm-build — WASM packaging oracle (TASK-243)

Extracted from the inline shell that used to live (triplicated) in
`pipelines/gates/contracts.pipeline.kts`, `pipelines/ci/full.pipeline.kts`
and `pipelines/maintenance/performance.pipeline.kts` (TASK-188 logic).

Cargo fingerprints decide rebuilds for the whole wasm graph. This tool only
decides whether the already-packaged files under `frontend/src/wasm/` still
verify against the cargo artifact that was just built, and repackages with
`npm run build:wasm` when they do not.

## Commands

- `node tools/wasm-build/wasm-build.mjs ensure` — pipeline stage behaviour:
  always `cargo build -p editor-wasm --release --locked`, then skip or
  repackage. The packaged artifact is the release profile: `build:wasm`
  runs `wasm-pack build --release` and the canonical `wasm-opt = ["-Oz"]`
  lives in `crates/editor-wasm/Cargo.toml` (TASK-306). The optimizer
  identity (state, source, effective mode, `wasm-opt --version`, profile
  flags) is resolved once, before the stamp comparison, and reused for
  the packaging invocation (TASK-706). When no working `wasm-opt`
  resolves (PATH, then the newest asdf binaryen toolchain install
  prepended to the child PATH), `ensure` repackages with `--no-opt` and
  warns; the skipped optimisation is reported, not hidden, and such a
  package never certifies an optimal release.
- `node tools/wasm-build/wasm-build.mjs verify` — read-only freshness check;
  exit 1 naming every mismatching stamp field (stale artifact detection).
- `node tools/wasm-build/wasm-build.mjs stamp` — print the expected stamp.

TASK-716 (canonical entry for `just build`): both user-facing release
entries delegate to this oracle exactly once — `just wasm-release` runs
`ensure` directly, `just build` and `npm run build` reach it through
`node ../tools/wasm-build/wasm-build.mjs ensure` in the npm `build`
script, and neither invokes `wasm-pack` separately beforehand. A fresh
stamp therefore packages zero times and a stale one exactly once per
release build (cargo fingerprints are still checked every time). The
isolated `npm run build:wasm` primitive remains available and keeps the
equivalent release profile (`--release`, `ASDF_BINARYEN_VERSION=133`,
wasm-opt flags from `crates/editor-wasm/Cargo.toml`); it does not write
the stamp, so the next `ensure` verifies and repackages once if its
bytes differ from the stamp.

Root resolution: `--root=<path>`, else `$WASM_BUILD_ROOT`, else the current
directory if it holds `Cargo.toml`, else its parent (pipelines run it from
`frontend/`). Commands go through `bld rust` when `bld` is on PATH.

## Stamp format (byte-compatible with the former shell)

10 lines in `frontend/src/wasm/.pipeline-stamp`: cargo artifact sha256,
wasm-pack version, rustc version, frontend `package.json` sha256, manifests
hash (sha256 over sha256sum lines for `../Cargo.toml`,
`../.cargo/config.toml`, `../crates/*/Cargo.toml`), then packaged signatures
for `editor_application_bg.wasm`, `editor_application.js`, both `.d.ts`
(whitespace-stripped, so prettier reformats stay fresh) and the packaged
`package.json`. Verified byte-identical against the shell computation on
2026-12-24.

TASK-706 (v2): an 11th line carries the optimizer identity, a single
canonical string `v1|state=…|source=…|mode=…|version=…|flags=…` where
state is `available|missing`, source is `path|toolchain|missing`, mode is
the effective `optimized|no-opt`, version is the first line of
`wasm-opt --version` (empty when missing), and flags are the declared
`[package.metadata.wasm-pack.profile.release] wasm-opt = [...]` list from
`crates/editor-wasm/Cargo.toml`. Resolved before comparing, so
missing→available, available→missing, any version/flags change and
no-opt→optimized all invalidate with reason `optimizer-identity`. The
10 v1 fields keep their exact order, so index-based readers are
unaffected. A legacy 10-line stamp cannot prove optimizer state and
conservatively never verifies: it forces exactly one repackage that
writes the v2 stamp. A `--no-opt` package may be fresh (`verify` ok) but
is reported with `optimal: false` and never certifies an optimal
release.

## Tests

`node --test tools/wasm-build/wasm-build.test.mjs` — fixture workspace with a
fake command runner (no cargo/npm/network). Covers: first package + verify,
skip when fresh, invalidation by manifest and by `package.json` changes,
stale packaged artifact, corrupted stamp, missing packaged file,
whitespace-only `.d.ts` reformat, cargo rebuild forcing repackage, and
(TASK-706) optimizer identity hash sensitivity, v1/v2 stamp round-trip,
valid warm hit, legacy-stamp conservative invalidation,
missing↔available flips, version and profile-flag changes, and no-opt
never certifying an optimal release.

## Quick gate measurement (method + baseline)

Method: `pipelinek run pipelines/ci/quick.pipeline.kts` timed with bash
`TIMEFORMAT`, at commit cd3d703 + this change, on this machine.
Cold = same run with `CARGO_TARGET_DIR` pointing at a fresh empty temp dir
(removed afterwards; 630M of artifacts were produced there, proving the
cold path really compiled). Baseline: first measurement of this gate in
this worktree; no earlier frío/caliente pair exists to compare against.

| Run | real | user | sys | cargo test compile |
| --- | --- | --- | --- | --- |
| warm | 69.4s | 80.8s | 11.6s | 55.2s |
| cold (fresh CARGO_TARGET_DIR) | 67.5s | 104.2s | 16.2s | 46.8s |

Update (TASK-262): the living, reproducible baseline now lives in
`tools/pipeline-inventory/budget-baseline.json` (refresh via
`node tools/pipeline-inventory/budget.mjs --write-baseline --gate`);
the table below stays as the TASK-243 historical record.

Both runs SUCCESS (editor-model: 574+ tests green). Honest reading: neither
run meets the ≤60s objective stated in `quick.pipeline.kts`; the gate is
dominated by the `editor-model-tests` compile, and in this worktree the
default target dir was not warm for the test profile, so warm ≈ cold here.
This change does not alter quick-gate cost (it touches no quick stage);
the numbers are the declared baseline for future regressions.

## Limits

- Live `ensure`/`verify` against a packaged wasm tree was NOT_RUN in the
  TASK-243 worktree (no `frontend/src/wasm/` checkout there); behaviour is
  proven by the fixture tests plus the live manifest-hash probe
  (byte-identical to shell, change detected, revert restores).
- Single worker, declarative environments, no GitHub Actions (unchanged).
