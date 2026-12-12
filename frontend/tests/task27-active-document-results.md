# TASK-27 — Spike: ActiveDocument (document tabs) vs global EditorMode

Decision: **ADAPT** — keep the tab bar + generalized dirty guard
(prototype below, retained in the worktree), do not replace
`EditorMode` wholesale. A full ActiveDocument migration is not
justified yet: its expensive half is backend (per-asset slots), not
the React mode state, and the measured defects are already fixed by
the small prototype slice.

Supervisor: record this verdict in Backlog.md on TASK-27 closure
(AC3). This file is the evidence draft; the task file stays untouched
by the spike.

## Setup

- Worktree `/tmp/task27-wt`, branch `task-27-active-document-spike`
  off `origin/main` (`2127a02`).
- Spec: `frontend/tests/task27-document-navigation.spec.ts` (7 tests,
  Playwright, real Chromium headless, real WASM) +
  `frontend/playwright.task27.config.ts` (dedicated port 5174:
  the shared domain config's `reuseExistingServer` on 5173 silently
  bound to another worktree's Vite during this spike — measured,
  see Residuals).
- AC1 tests ran pre-prototype (characterization pins); AC2 tests ran
  RED pre-prototype, GREEN post-prototype. Falsation: with the tab
  guard condition broken (`if (false)`), the dirty-guard test fails
  (dialog never appears, mode switches silently) — run, observed,
  guard restored.

## Characterization of current navigation (pre-prototype)

Modes (`EditorMode`, defined **four times**:
`App.tsx:94`, `components/MenuBar.tsx:8` (canonical import),
`editorModeBridge.ts:24`, `components/Dock/RightDock.tsx:34`):
`scene | asset-authoring | logic | code | play | world`.
Single global `useState` in `useEditorWorkspaceController`;
`setEditorMode` called from 12 files / 64 refs (menus, palette,
search bridges, tutorial, test bridge `window.__setEditorMode`).

What already exists:

- **Scene tabs**: `SceneTabs` in `CenterDock` — multi-scene tabs with
  per-scene dirty dot (`SceneInfo.is_dirty` from backend) and a
  save/discard/cancel guard on tab switch (`handleTabClick` →
  `UnsavedChangesDialog`). The document-tabs pattern exists for
  scenes only.
- **Exactly one open asset**: `useSceneAssets` holds one
  `activeAssetId`/`assetDoc`; the backend has one open-asset slot.
  Dirty = `AssetLogState.dirty`. Guard exists ONLY on the
  Back-to-Scene path (`handleBackToScene` → `AssetUnsavedChangesDialog`).
- **Logic**: `LogicGraphEditor` mounts only in logic mode
  (`useAppModeController`); graph persists in backend
  (`useLogicGraph` re-reads on mount) but local UI state
  (`pickerDone`, ReactFlow nodes) is lost on every switch — the
  recipe picker reappears on re-entry.
- **Code**: same lazy mount pattern; dirty exists in `CodeEditor`
  (` • unsaved`) but no guard on mode switch.
- **Play** is a mode, not a document; shortcuts disabled in play.
- Shortcuts (`useKeyboardShortcuts` via `useAppShortcuts`):
  mode-aware undo/redo (scene log vs asset log), Ctrl+K palette,
  `?` cheat sheet, F2 rename, F fit, N new entity (scene only),
  Delete/Backspace, Esc/Ctrl+A (App-level).

### Measured journeys (AC1, real UI clicks + bridge where no UI exists)

| Route | Preserved | Lost / blocked | Evidence (spec test) |
|---|---|---|---|
| scene → logic (Tools menu) → scene | Scene selection (controller state), scene log size unchanged | Logic editor local state: re-entry shows recipe picker again; graph itself survives in backend | AC1#1 PASS pre-prototype |
| logic → scene return path | — | **No UI button exists** (ModeContextBar has Back only for asset; menus/palette have no "open scene"). Only Play→Stop cycle or `__setEditorMode` bridge | AC1#1 (bridge used, labeled) |
| scene → play → scene (real buttons) | Selection preserved | Shortcuts disabled in play (by design) | AC1#2 PASS |
| asset dirty → Back to Scene | Cancel: still asset mode, edit intact. Save&Leave: edit persisted (reopen contains it) | 1 extra dialog click when dirty | AC1#3 PASS pre-prototype |
| asset A dirty → open asset B (pre-prototype) | — | **A's unsaved edit silently dropped**: no dialog, B replaces A in the single backend slot | AC2 second-asset test RED pre-prototype (`asset-unsaved-dialog` not found) |
| asset dirty → `__setEditorMode("scene")` (bridge/palette paths) | Asset stays open in backend slot (no loss by itself) | Guard bypassed entirely — mode changes with no prompt | Code: `setEditorMode` has no guard; only handlers do |

Effort (clicks, measured): scene→logic 3 (Tools, item, recipe);
logic→scene **impossible via UI** (workaround Play→Stop = 2 clicks +
play-mode side effects); scene→asset 3 (palette/path + Open);
asset→scene 1 (+1 dialog when dirty); open 2nd asset 1 (silent loss).

## Prototype (AC2, retained)

Smallest vertical slice validating the direction on the real flow:
document tabs over the existing global mode + the existing asset
dialog generalized into a deferred-target guard.

- `hooks/useEditorWorkspaceController.ts` (+33): `documentTabs`
  (document modes opened this session, scene first; registered
  inside `setEditorMode` itself, so menus/palette/bridge all
  register for free) and `pendingDocumentTarget`
  (`{type:"mode"} | {type:"asset"}`).
- `components/DocumentTabs.tsx` (new, pure presentation): tab per
  opened document mode, dirty dots for scene/asset, testids
  `task27-doc-tabs`, `task27-doc-tab-<mode>`.
- `hooks/useSceneHandlers.ts` (+60/−5): `handleActivateDocumentTab`
  (blocks leaving a dirty asset behind the existing dialog),
  `handleOpenAsset` guard (second asset while dirty → deferred),
  Save/Discard continue to the deferred target (mode or asset),
  Cancel clears it. Legacy Back-to-Scene behaviour unchanged when
  no target is pending.
- `App.tsx` (+40): wiring + Ctrl+1..4 tab activation (input-focus
  guard matching existing shortcuts).
- `components/AppShell.tsx` (+12): renders the bar under the header.

Footprint: **+140/−5 across 4 files + 1 new component**; no Rust,
no API change, `EditorMode` and all 64 `setEditorMode` callers
untouched.

Validated in browser (7/7 spec tests):

- Tab bar appears after visiting logic; tab click and Ctrl+2/Ctrl+1
  switch modes (the previously missing logic→scene UI path: 1 click).
- Dirty guard: tab switch away from dirty asset BLOCKED (mode stays
  `asset-authoring`); Cancel preserves edit; Save&Leave persists it.
- Second-asset guard: opening B while A dirty blocks; header still
  shows A; Discard&Open lands on B (A's edit gone *by explicit
  choice only*).
- Shortcuts preserved: undo routing follows active tab (asset
  Ctrl+Z exhausts asset log in asset tab; scene Ctrl+Z decrements
  scene log cursor in scene tab).

## Blast radius of a full migration (measured, post-prototype tree)

| Surface | Count |
|---|---|
| src files referencing `EditorMode` | 20 (19 pre-existing + new DocumentTabs) |
| `editorMode` references | 120 |
| `setEditorMode` references / caller files | 64 / 12 |
| Separate `type EditorMode` definitions | 4 |
| Test specs using `__setEditorMode`/`getEditorMode` bridge | 11 |
| Backend single-slot constraints | asset open slot (1), logic active graph (1), code dirty (unguarded) |

A wholesale replacement would touch all 20 files plus Rust asset
session state for true multi-asset documents — disproportionate to
the measured benefit, since the prototype already delivers tabs,
guards and shortcuts on top of the global mode.

## Verdict: ADAPT

Keep: document tabs derived from mode registration, generalized
dirty guard (incl. the second-asset data-loss fix), Ctrl+1..4.
Do not keep: any wholesale `EditorMode` → `ActiveDocument` rewrite.

Exact first slice if pursued (in order):

1. **Logic keep-alive**: stop remounting `LogicGraphEditor` on tab
   switch (render hidden once opened, or persist `pickerDone` +
   open graph id) — removes the one measured state loss that tabs
   alone don't fix. (~1 file + spec: re-entry shows graph, not picker.)
2. **Code dirty guard**: route code-mode exit through the same
   pending-target dialog pattern using `CodeEditor`'s dirty flag.
3. **Unify the 4 `EditorMode` definitions** into `editorModeBridge`
   (mechanical, prerequisite for any deeper refactor).
4. Only then, if multi-asset editing is actually demanded:
   backend per-asset sessions (Rust) — separate spike.

Compatibility: prototype is additive; bridge, menus, palette,
shortcut routing unchanged (regressions below). Tabs are
session-local (no persistence), matching today's mode state.

## Verification (exact)

- `npm ci` + `npm run build:wasm` in worktree: OK.
- `npx playwright test --config=playwright.task27.config.ts`:
  **7 passed** (AC1×3 characterization + AC2×4 prototype).
  Pre-prototype: AC1 logic/play/asset-back PASS; AC2 tab tests FAIL
  (no tab bar); second-asset test FAIL (silent loss reproduced).
  Falsation (guard `if(false)`): dirty-guard test FAIL as required;
  restored.
- Regressions on port 5174: `mode-context-bar.spec.ts` +
  `multi-scene.spec.ts` PASS; `keyboard-shortcuts.spec.ts`
  37 passed region-wide with **3 pre-existing failures** (same 3 on
  unmodified src via stash baseline: undo visibility/pixel-diff +
  input-guard click stability) — not caused by this change.
- `tsc --noEmit` OK; `eslint` on touched files OK (max-warnings 0);
  `prettier --check` OK; `npm run build:check` OK (initial JS
  146.38 KB gzip / 380 KB budget).

## NOT_RUN / residuals

- NOT_RUN: full suite / @full cohort; code-mode dirty journey;
  world-mode tabs (excluded by design: play/world are not documents);
  tab persistence across reload (tabs are session-local, as is mode).
- Residual (measured): logic picker remount loss remains (slice 1
  above). Bridge `__setEditorMode` intentionally unguarded (test
  hook; palette "Open Project Browser" likewise switches mode
  without guard, but the asset slot is not replaced so no loss).
- Residual (probe-verified, pre-existing): keyboard undo moves the
  log cursor but `get_scene_snapshot`/hierarchy keep showing head
  state — entity visibility is not a valid undo oracle; the 3
  failing `keyboard-shortcuts.spec.ts` undo tests encode the old
  expectation and fail on base too.
- Residual (infra): shared Playwright port 5173 `reuseExistingServer`
  can bind another worktree's Vite; this spike used 5174.
- HierarchyPanel untouched (TASK-30 worker owns it in parallel).
