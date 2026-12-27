# Capability coverage map (TASK-563, R15 LUMI-09)

Honest map of declared capabilities x surfaces contrasted with
executable witnesses. Generated, never hand-kept: the R15
`cobertura.tsv` projection (114 capabilities, 6 surfaces, 27 direct
anchors + 87 family suggestions, no assignment accrediting function)
is **not** maintained as a second catalog. Regenerate instead:

```sh
node tools/pipeline-inventory/capability-coverage.mjs            # map + gaps + ranking
node tools/pipeline-inventory/capability-coverage.mjs --matrix   # derived 114x6 matrix (stdout only)
node tools/pipeline-inventory/capability-coverage.mjs --check    # exit 1 only on broken native references
```

Snapshot basis for every count below: HEAD `7a7da75` plus the parallel
TASK-555/TASK-556 working tree at measurement time (2026-12-27). The
catalog itself (`crates/editor-protocol/capabilities.json`, golden of
the executable inventory in `crates/editor-protocol/src/inventory.rs`,
TASK-171) is unchanged by parallel work and pins 114 capabilities.

## How the matrix is regenerated

- Source: `crates/editor-protocol/capabilities.json` (version 4):
  114 capabilities — status `available` 96, `ui-only` 18 (zero
  `not-implemented` entries today) — each with literal `surfaces` and
  `ui_only_surfaces` fields (TASK-287) plus its derived passport.
- Cell derivation (same rule the parity matrix uses): surface not
  declared -> `not-applicable` when the passport exception declares
  `MCP/CodeMode not applicable:` for mcp/code-mode (8 cells each:
  `scene.open`, the 5 `selection.*`/`change_set.*` ops, the 2
  `editor-sdk.*` entries), else `not-exposed`; declared `ui_only`
  surface -> `ui-only`; else `available`.
- Equivalence check run for TASK-563: derived matrix vs
  `/tmp/r15/cobertura.tsv` with `not-applicable`/`not-exposed`
  collapsed to the TSV's `not-implemented` spelling — **114 rows,
  0 mismatching rows**. The TSV is a projection snapshot, not an
  input; future catalog changes flow through the golden + derivation.

Cell counts (114 capabilities per surface):

| surface | available | ui-only | not-applicable | not-exposed |
|---|---|---|---|---|
| gui | 62 | 28 | 0 | 24 |
| cli | 83 | 0 | 0 | 31 |
| sdk | 85 | 0 | 0 | 29 |
| mcp | 82 | 0 | 8 | 24 |
| web-mcp | 20 | 0 | 0 | 94 |
| code-mode | 83 | 0 | 8 | 23 |

## What counts as evidence (and what does not)

Only behavior tests with observed effect associate (AC1); the
passport signal never upgrades into a per-operation witness:

- **Nominal witness**: exact capability id as a quoted literal in a
  wired behavior corpus — native `crates/editor-application/tests/*.rs`
  + `crates/editor-bevy/tests/*.rs`, GUI `frontend/tests/**/*.spec.ts`
  (wired subset from `specCoverage`), unit `frontend/src/**/*.test.ts`.
  `crates/editor-protocol/tests` (declaration coherence — they observe
  the catalog, not an operation's effect) and production `src/` do
  not count. Wiring orphans come solely from `inventory()`; this tool
  adds no second orphan model.
- **Producer signal** (secondary): operation suffix as a delimited
  token in a native file that nominally witnesses some capability
  (e.g. `anim_clip_rename_*` test fn). Generic verb suffixes
  (`create`, `delete`, `get`, ...) never signal.
- **Passport**: `verified` (91/114) is a class-level declaration from
  the adapter-crate contract gate (`verified_of`, inventory.rs),
  reported as its own signal. 27 of the passport-verified operations
  additionally lack any nominal witness once declaration tests are
  excluded from the witness corpora: passport language overstates
  per-operation attribution, which is exactly the gap this map shows.
- **Receipts**: `target/pipeline-receipts/contracts.json` at snapshot
  carries head `1244ea6b` — stale vs HEAD `7a7da75` — and is
  gate-level only. Freshness is reported only against caller-supplied
  `--receipt-head/--receipt-tree` via the shared receipt contract and
  never changes a verdict: **wired != executed, executed-at-gate !=
  witnessed-per-capability**. No capability below is called verified
  on receipt grounds.

Verdicts partition the catalog exactly once: `con-testigo` 64,
`declarado-sin-testigo` 30, `sin-evidencia` 20, `solo-unidad` 0.
Separately, 37 `con-testigo` capabilities have per-surface gaps
("evidence, but not on this surface") — e.g. `scene.create` (native
witnesses, GUI gap: gaps=gui) and `entity.rename` (GUI/unit
witnesses, native gaps: gaps=cli,sdk,mcp,code-mode). Not-applicable
and not-exposed cells are never evidence gaps.

## Capabilities without executable evidence (literal lists)

### `sin-evidencia` — 20 (no nominal witness, passport unverified)

All 20 `frontend-workspace` kinds (18 `ui-only` + 2 `available`):
`editor.openConfirmDialog`, `editor.openPromptDialog`,
`editor.openSaveSceneModal`, `editor.openExportRustModal`,
`editor.openValidationCenter`, `editor.closeModal`,
`editor.setEditorMode`, `editor.selectEntity`, `editor.setSelection`,
`editor.clearSelection`, `editor.selectAll`, `editor.markClean`,
`editor.markDirty`, `editor.requestSceneSwitch`, `editor.sceneCreate`,
`editor.sceneSwitch`, `editor.sceneDelete`, `editor.sceneRename`,
`editor.dispatchCommand` (write), `editor.getSceneSnapshot` (read).
Their GUI exercise today is flow-level (267 wired Playwright specs,
2 UAT scenarios in `docs/uat/scenarios.yaml` referencing
`task41-canonical-game.spec.ts` / `task46-shared-uat-scenarios.spec.ts`)
with no per-capability nominal witness. Note `edit.delete`,
`edit.undo`, `edit.redo` are `con-testigo` (spec literals in
`task350-disabled-reasons.spec.ts` / `task464-shared-availability.spec.ts`).

### `declarado-sin-testigo` — 30 (passport verified, no nominal witness)

`scene.rename`; `instance.place`, `instance.remove`;
`asset.import`, `asset.create`, `asset.list`, `asset.open`,
`asset.add_entity`, `asset.paint_tile`, `asset.erase_tile`;
`logic.open`, `logic.list`, `logic.node_types`, `logic.remove_node`,
`logic.set_node_field`, `logic.disconnect`, `logic.apply_command`,
`logic.unbind`; `anim.clip_rename`, `anim.clip_list`,
`anim.marker_add`, `anim.marker_remove`;
`editor-mcp.discover` (producer tokens in 6 files),
`editor-mcp.describe`, `editor-mcp.inspect`, `editor-mcp.scene.get`,
`editor-mcp.scene.list`; `editor-sdk.persistent-transport`,
`editor-sdk.runtime-session`; `editor-codemode.run`.

Material caveat, sample-audited against real traces (AC: revisión
contra trazas reales): most of the native 30 **are** exercised
indirectly through hyphenated binary command names or service APIs
that the nominal rule deliberately does not credit — e.g.
`logic-apply` (`logic_animation_cli.rs:570`), `logic-disconnect`
(`:466`), `logic-remove-node` (`:590`), `logic-set-node-field`
(`:393`), `bind_unbind_and_animation_lifecycle_with_undo` (`:603`),
`asset-paint-tile`/`asset-erase-tile` (`authoring_cli.rs:679/:708`),
`instance-place`/`instance-remove` (`authoring_cli.rs:572/:638`),
`scene-rename` (`authoring_cli.rs:483`), `anim-marker-add`
(`logic_animation_cli.rs:789`), `asset-create` (`authoring_cli.rs:548`),
`asset-import-batch` (`scene_cli.rs:447`, adjacent batch operation),
`add_entity_*` (`crates/editor-bevy/tests/asset_command.rs`).
So `declarado-sin-testigo` reads precisely: *declared and indirectly
exercised, but with no attributable nominal witness*. The map is the
honest lower bound of nominal evidence, not a claim of dead code.

### Broken references and orphans

- Broken nominal references (operation-shaped dotted literals with a
  catalog family prefix naming no catalog id/alias/gallery entry):
  **native 0, frontend 0**; `--check` exit 0 measured. Adjudicated
  non-findings from the looser scan: `gallery.character-creature` et
  al. are manifest entry ids (`gallery/*.gallery.json` top-level
  `id`, 4 entries, excluded by derivation); `discovery.rs`,
  `gallery.rs`, `scene.json` are file names; `gallery.from-gallery`
  is a fixture entry tag (`changeset_service.rs:865`);
  `edit.new-entity` (`task446-action-catalog.spec.ts:150`) is a
  frontend action-catalog id outside the capability catalog — a
  catalog-completeness candidate for the inventory owners, not a
  broken capability reference; `scene.entities`
  (`task29-hierarchy-index.spec.ts:20`) is a doc comment.
- Orphan suites are reported by `inventory()`, not re-derived here.
  At snapshot it flags exactly 1: `task556-lumi-import.spec.ts`
  (parallel TASK-556 work in progress, not this change), which also
  turns `budget.mjs --check` red for that cause alone
  (`spec orphans: 1 (must be 0)`); specs declared 267/268, rust
  targets 209 at measurement time.
- Dynamism (AC2) is test-proven in `inventory.test.mjs` (TASK-563
  cases): adding a catalog capability with no witness puts it in the
  ranking; removing witness text reopens the gap. Scenario tasks
  keep integrating their own specs through the existing wiring
  (`docs/uat/scenarios.yaml` references specs; no new DSL, TASK-46).

## Next test by impact (written criterion)

Score = **risk x frequency x gapFactor / cost**, all inputs on-disk:

- risk: effect weight — `external-write` 3, `write` 2, `read` 1.
- frequency: declared surface breadth (`surfaces.length`); no usage
  telemetry exists in the repo, so breadth is the only honest proxy.
- gapFactor: `sin-evidencia` 1.0; passport-only without producer
  token 0.85; with token 0.6.
- cost: cheapest closing lane — native focal Rust 1, GUI Playwright
  3, WebMCP-only 4 (classes scaled by budget-baseline legs, e.g.
  `gallery_corpus` warm 0.65 s; not per-test stopwatch claims).

Ties break by larger unwitnessed-family blind spot, then verdict,
then fewer producer tokens; id only stabilizes (never primary).
Top of the ranking (15 capabilities tie at score 12.75 =
3 x 5 x 0.85 / 1): `logic.apply_command`, `logic.disconnect`,
`logic.remove_node`, `logic.set_node_field`, `logic.unbind`
(family logic, 8 gaps), then `asset.add_entity`, `asset.create`,
`asset.erase_tile`, `asset.paint_tile` (family asset, 7 gaps;
`asset.import` scores 9.0 via a single producer token), then
`anim.clip_rename`, `anim.marker_add`, `anim.marker_remove`,
`instance.place`, `instance.remove`, `scene.rename`.

**Selected next test: nominal MCP witness for `logic.apply_command`.**
It heads the ranking (top score, largest blind-spot family), and the
trace audit shows what is missing precisely: a binary-level trace
exists (`logic-apply`, `logic_animation_cli.rs:570`) but no
dotted-id witness on any surface — the MCP/CodeMode cells are
unattributed. The test (future task, not this one): one focal Rust
integration test in the `mcp_stdio` pattern calling MCP tool
`logic.apply_command`, asserting the applied graph effect and its
undo inverse, run as a single-target focal command. Estimated cost:
class 1 (native focal lane; warm single-target scale per budget
baseline legs is seconds, plus test-authoring of roughly 40-80
lines) — **estimate, not measured in TASK-563** (no battery run by
instruction). Runners-up in the same test shape, in ranking order:
`logic.disconnect`, `logic.remove_node`, `logic.set_node_field`,
`logic.unbind`, then the asset family. Frontend `sin-evidencia`
kinds rank low by cost (3) despite gapFactor 1.0 (best:
`editor.dispatchCommand` 2 x 1 x 1.0 / 3 = 0.67) and should be
closed by GUI specs owned by scenario tasks, not ahead of the
native tie group.

## Selector cost: cold vs warm, by role (AC3)

The selector is stateless (full corpus scan per run; nothing to
cache): cold run 1.749 s vs immediate warm run 1.716 s wall
(±2%, machine noise) — there is no cold/warm gap to buy back, and
the receipt check adds no measurable step (informational only, see
above). Per-role witness costs are the ranking's cost classes:
native focal Rust = 1 (seconds warm, shares gate-built binaries),
GUI Playwright = 3 (browser + own-port server per spec, TASK-554
focal measurements), WebMCP session = 4 (compatible browser + CDP
lane, `webmcp-real-session.spec.ts`). This tool adds **no pipeline
stage, no remote agents and no video requirement**; `--check`
exists for a future wiring decision (with baseline refresh) but is
deliberately not plugged into Quick/contracts here, so gates and
receipts stay exactly as they were.

## Limitations

- Nominal attribution misses hyphenated binary commands and
  service-level tests (documented above with file:line traces);
  counts are a lower bound of exercise. Closing the top group is
  precisely the selected-test queue.
- Native cells share one witness verdict per capability: the shared
  scene-CLI dispatch backs cli/sdk/mcp/code-mode, but a CLI binary
  trace does not by itself prove the MCP transport cell — hence the
  selected MCP-nominal test rather than a claim.
- GUI/WebMCP cells need surface-appropriate witnesses (browser
  specs); node-proof literals alone never close a GUI cell.
- Frequency is surface breadth, not measured usage; if telemetry or
  scenario weighting appears, it replaces that proxy in `scoreGap`.
