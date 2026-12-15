# Branch Protection — superseded by PipelineK local (TASK-121, 2026-12-15)

Operator norm: no GitHub Actions. All pipelines are local PipelineK definitions
under `pipelines/`; GitHub is only a code store and no merge gate depends on
GitHub checks. The `.github/workflows/` definitions were deleted after local
equivalence was proven (full local run `1620f164-2e3a-41ee-9c65-6014a2aa30fc`,
outcome success, on commit `69b7141`).

## Local gate (run before pushing to main)

```bash
pipelinek validate pipelines/ci/full.pipeline.kts
pipelinek run --rerun \
  --db /tmp/pipelinek-xdg/pipelinek-bevy-2d-editor-main/run.sqlite \
  --control-root /tmp/pipelinek-xdg/pipelinek-bevy-2d-editor-main/control \
  pipelines/ci/full.pipeline.kts
```

Stages mirror the former `ci.yml` + `archcheck.yml` gates: docs-check,
editor-model purity, architecture fitness, cargo graph, globals inventory,
frontend build + bundle budget, Rust workspace, and the full Playwright cohort.
`pipelines/maintenance/performance.pipeline.kts` is the non-blocking daily
performance pipeline; `pipelines/gates/contracts.pipeline.kts` holds the
contract checks.

## Historical note

Before 2026-12-15 this document listed five required GitHub status checks
(Rust workspace, Frontend static gates, Frontend build and bundle budget,
Documentation drift check, Architecture fitness). They were enforced via
GitHub Settings branch protection. That mechanism is retired; do not re-enable
GitHub checks as merge gates.
