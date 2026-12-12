# TASK-36 — Hierarchy virtualization gate: measurements and verdict

Condition (AC1): virtualize only if the post-TASK-29 panel misses the
measured interaction budget at 10k entities. TASK-33 measured the index
algorithm only (98.8 ms legacy vs 1.8 ms indexed depth computation, Chromium);
the full React render cost below was unmeasured until this task.

## Setup

- Spec: `frontend/tests/task36-hierarchy-virtualization.spec.ts` (Playwright,
  real Chromium headless) + harness `task36-harness.html/.tsx` mounting only
  `HierarchyPanel` with a synthetic scene (100 roots × root+9 children+90
  leaves = 10,000 entities, depth ≤ 1, array order = render order).
- CPU throttling: Chromium CDP `Emulation.setCPUThrottlingRate` at 4x
  (availability verified in-run: `cpuThrottleAvailable: true`), approximating
  a low-end laptop. Latencies measured in-page (`performance.now` /
  MutationObserver) under that throttle unless marked unthrottled.
- Heap: CDP `Performance.getMetrics` `JSHeapUsedSize` delta across the test
  (`performance.memory` is absent in the headless shell).
- App-level corroboration: the real editor (`load_scene_json`, 10k entities,
  WASM built) mounts 22 rows / 98 panel nodes after the change (was
  10,000 / 40,010 before, measured with the same probe), panel capped to its
  scrolling dock ancestor (346 px), first row visible in 1,947 ms wall
  (was 5,584 ms). Screenshot inspected: mid-list selection renders correctly
  (`Root 5000` selected, children indented).

## Budget definition

Frame budget 16.7 ms; interaction-to-paint above ~100 ms feels sluggish
(INP "good" is < 200 ms). Verdict thresholds at 10k under 4x throttle:
select / scroll-step / search p50 ≤ 100 ms. Defined before the *after*
runs, derived from the setup — not from the results.

## Before (origin/main panel, harness)

| Metric | Value |
|---|---|
| Mount, unthrottled | 911 ms |
| Mount, 4x | 3,843 ms |
| Reload wall, 4x | 6,796 ms |
| Select p50, 4x (click → `.selected`) | 3,773 ms |
| Scroll step p50, 4x | 24 ms |
| Search → needle, 4x | 751 ms |
| Panel DOM nodes / mounted rows | 40,004 / 10,000 |
| Heap delta | +27.1 MB |

Selection re-renders every row (fresh closures per row), ≈0.38 ms/row at
4x. Select misses the 100 ms budget by ~38×. **Verdict: VIRTUALIZE.**

## Change

`HierarchyPanel.tsx` only (+261/−3 lines, then +height-cap fix):

- Above `VIRTUALIZE_THRESHOLD = 250` visible rows, render only the viewport
  window + 15 overscan rows between two spacer divs. Threshold derivation:
  100 ms ÷ 0.38 ms/row ≈ 260 → 250. Below the threshold the legacy
  render-all path is byte-identical.
- Order, depth indentation (`hierarchyIndex.depthById`), selection and
  search filtering untouched: `visibleEntities` remains the single source.
- Panel height capped to the nearest scrolling ancestor (`overflow-y:
  auto/scroll`) via panel-scoped inline style + `ResizeObserver`; without
  this the real dock (`dock-body` scrolls, wrapper block grows) makes the
  zone content-height and windowing never engages (measured: 315,000 px).
- Keyboard (AC2), both paths: roving tabindex (focused ?? selected ?? first),
  Arrow/Home/End/Page move focus **and** selection together, adjust scroll so
  the target row mounts, then focus it after commit (`preventScroll`).
- Editing a row that scrolls out of the window commits/cancels with the
  existing rename rules (blur never fires on unmount).

## After (same harness, same run shape)

| Metric | Before | After | Factor |
|---|---|---|---|
| Mount, unthrottled | 911 ms | 97 ms | 9.4× |
| Mount, 4x | 3,843 ms | 257 ms | 15× |
| Reload wall, 4x | 6,796 ms | 422 ms | 16× |
| Select p50, 4x | 3,773 ms | 41 ms | 92× |
| Scroll step p50, 4x | 24 ms | 47 ms | 2× slower, within budget |
| Search → needle, 4x | 751 ms | 24 ms | 31× |
| Panel DOM nodes / mounted rows | 40,004 / 10,000 | 154 / 37 | 260× |
| Heap delta | +27.1 MB | +4.6 MB | 5.9× |

Scroll-step trade-off: window re-render per step costs ~47 ms at 4x
(≈12 ms unthrottled, under one frame) vs 24 ms for native scroll of the
full list. Within the 100 ms budget; accepted.

## Evidence

- `task36-hierarchy-virtualization.spec.ts`: budget measurement (logs
  `TASK36_MEASURE` JSON, writes `task36-measurements-<phase>.json`),
  keyboard traversal (70× ArrowDown across the window edge, focus +
  selection + in-viewport assertions, ArrowUp back), search ancestors/
  depth/order at 10k, selection survives scroll away/back. 4/4 pass.
- Regression (isolated-port domain mirror): task29 index (10 tests),
  task29 search, entity-drag-drop, hierarchy-badges, hierarchy-logic-actions
  — 24 passed; 2 failures (`hierarchy-badges.spec.ts` LogicBadge,
  `hierarchy-logic-actions.spec.ts` logic buttons) reproduce identically on
  the unmodified base panel → pre-existing, not this change.
- `tsc --noEmit` clean (with WASM built), `eslint` on the panel clean,
  `prettier --check` clean, `npm run build:check` passes bundle budgets.
- Screenshot pixel-diff before/after: **NOT_RUN** — DOM assertions already
  prove row identity/order/depth; the after-state screenshot was captured
  app-level and inspected. A pixel diff would need a base-panel capture
  mid-session for marginal gain.

## Residuals

- Rows with the “Open Logic” button are a few px taller than the measured
  plain-row height; spacer math drifts slightly across such rows.
- Drag targets exist only for mounted rows (no scroll-to-drag-target).
- Semantic tree roles / expand-collapse are still TASK-30 scope; this
  change adds keyboard traversal only, preserving the flat indented list.
