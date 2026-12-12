# TASK-42 — First-contact keyboard UAT protocol (assisted session)

Proxy location justification: this file lives in `docs/uat/` next to the
adopted UAT registry (`scenarios.yaml`, TASK-46) and the existing
`UAT_*.md` case documents, because its script is derived from that
registry's human steps. It is the assisted-UAT protocol for TASK-42 —
not a parallel report: findings recorded here are transferred by the
supervisor into Backlog.md task notes (TASK-42 AC2), and the
PASS/FAIL/NOT_RUN record below is the task's AC3 evidence.

## Honest status

| Part | Status |
| --- | --- |
| Automated keyboard validation (AC1 automatable part) | DONE — `frontend/tests/task42-first-contact-a11y.spec.ts`, 16/16 PASS in the production profile (see Automated evidence) |
| Human session with a person outside the code (AC2) | **NOT_RUN** — no external participant was available to the automated run; nobody fabricates one |
| AC3 record | This file (Results) + the TASK-42 worker report to the supervisor |

**Exact unblock condition for AC2:** one assisted session of about
30 minutes with one person who has not contributed code to this
repository, following the script below against the production build,
with observations recorded in the Results section. Until that session
happens, AC2 stays NOT_RUN and TASK-42 must not be marked Done on the
strength of the automated run alone.

## Setup (facilitator, before the session)

Production build (never the dev server for this validation):

```sh
cd frontend
npm ci
cd ../crates/editor-wasm && wasm-pack build --target web --release \
  --out-dir ../../frontend/src/wasm
cd ../frontend && npx tsc && npx vite build
npx vite preview --port 5221 --strictPort   # terminal stays open
```

Environment note from the automated run: the `wasm-opt` step of
`wasm-pack build --release` failed in the validation environment
(binaryen 133 rejects the input; no versioned 132 shim), so the
unoptimized release WASM (45 MB) was served. Functionally identical;
record if the same happens here. Label every result with the profile
actually used — if `vite preview` cannot be used, write "devserver"
instead of silently upgrading the claim.

Participant setup:

- Fresh browser profile (empty storage/OPFS), Chromium, desktop size.
- Open `http://localhost:5221/` **without** `?skip-welcome=1` for T0;
  the facilitator adds the parameter afterwards if the welcome overlay
  blocks the rest (`?skip-welcome=1`).
- Instruction to the participant, verbatim: *"Please complete each
  task using only the keyboard — no mouse. Think aloud. There are no
  wrong answers; if you get stuck, say so instead of guessing."*

Facilitator rules: do not hint before the participant has been stuck
for 2 minutes on a task; note the exact step where they stopped; do
not touch the keyboard except to read the screen. Screen-reader use
is welcome but not required; if the participant uses one, note which
one (NVDA/JAWS/VoiceOver) — dialogue announcements (validation
messages, toasts, grab status) are part of what is being validated.

## Script (derived from scenarios.yaml UAT-SHARED-001/002 human steps)

Times are budgets, not pass/fail thresholds. For every task record:
completed unaided / completed after a hint / failed; approximate time;
the first confusing moment in the participant's own words.

| # | Task (say it this way) | Keyboard expectation being validated | Budget |
| --- | --- | --- | --- |
| T0 | "Dismiss the welcome screen and get to the editor." | Welcome dialog is reachable and its skip/tour buttons activatable by keyboard; focus lands somewhere sensible after dismissal | 2 min |
| T1 | "Create a new scene and name it whatever you like." | The `+` new-scene tab button is discoverable; the prompt dialog takes initial focus; typing + Enter creates the tab | 3 min |
| T2 | "Add two entities, then rename them `Player` and `Enemy`." | `+ Add Entity` by keyboard; hierarchy rows reachable; F2 rename (or inspector name field) commits and cancels cleanly | 5 min |
| T3 | "Without the mouse, select the second entity using only the hierarchy. How do you know which one is selected?" | Arrow-key navigation moves focus+selection together; selected row is visually and programmatically exposed | 2 min |
| T4 | "Give the `Player` entity a Sprite2D component from the inspector." | Add Component dropdown opens by keyboard, search filters, arrows+Enter pick `editor.Sprite2D` | 3 min |
| T5 | "Rename the selected entity from the inspector's name field." | Name field is labeled, editable, and commits predictably (Enter/blur) | 2 min |
| T6 | "Cancel whatever dialog you have open using the keyboard. Now open Help → About and close that dialog with Escape." | Escape closes dialogs from any focused control; focus returns somewhere usable afterwards | 3 min |
| T7 | "Save the scene. Then tell me how you know it saved." | File menu by keyboard (arrows), Save Scene modal, success toast is visible and announced (`aria-live`) | 3 min |
| T8 | "Open the command palette and use it to run Save Scene again." | Ctrl+K discoverability (button tooltip/hint), type-to-filter, arrows+Enter execute | 3 min |
| T9 | "Reload the page and bring your two entities back." | File → Load Project by keyboard; entities survive (UAT-SHARED-001 reopen step) | 3 min |
| T10 | (Only if time remains) "In the inspector, try to collapse and re-expand a section." | Section headers are focusable buttons with expanded state | 1 min |

Known non-goals / NOT_RUN inside the script (documented residuals,
do not count as participant failures): layer creation/persistence
(TASK-41 residual in scenarios.yaml), assigning entities to layers
(no UI today), saving under the display name instead of the scene id
in UAT-SHARED-002.

## Observation checklist (fill during the session)

Per task, tick what was observed; quote the participant verbatim for
any confusion. A task FAILS only if the participant cannot complete
it by keyboard, or completes it only by breaking the keyboard-only
rule.

- [ ] T0 welcome dismissed by keyboard; focus state after dismissal sensible
- [ ] T1 new scene created; dialog initial focus noticed or not needed
- [ ] T2 two entities added and renamed; rename path discovered without hints
- [ ] T3 second entity selected by arrows; participant can say how selection is shown
- [ ] T4 Sprite2D added by keyboard; dropdown state understandable
- [ ] T5 inspector rename committed; no data loss on blur
- [ ] T6 Escape closed both dialogs; focus afterwards was findable
- [ ] T7 scene saved; success evidence (toast) seen/heard without prompting
- [ ] T8 palette opened, command run; hints (footer/shortcut labels) noticed
- [ ] T9 reload + Load Project restored both entities
- [ ] T10 section collapse/expand reachable by keyboard

Global observations: tab order surprises; any moment focus was lost
(body/canvas); any text the participant could not read or hear;
anything they tried that silently did nothing.

## Where findings go

1. Fill the Results table below during/after the session.
2. Every problem found becomes a finding line here (task, reproduction
   steps, severity guess). The supervisor registers them in
   Backlog.md (TASK-42 notes / new bug tasks as appropriate) — do not
   create a parallel tracking document.
3. Blocking defects proven by the automated run are already fixed;
   new human-found blockers get a RED→GREEN regression case in
   `task42-first-contact-a11y.spec.ts` (or a sibling spec) before the
   fix, per the task's minimal-fix rule.

## Automated evidence (2026-12-12, production profile)

Command:

```sh
cd frontend && npx tsc && npx vite build
TASK42_PROFILE=production npx playwright test \
  tests/task42-first-contact-a11y.spec.ts \
  --config=playwright.task42.config.ts --reporter=line
```

Profile label: **production** — `vite build` output served by
`vite preview` on port 5221 via `playwright.task42.config.ts`;
release WASM without the `wasm-opt` step (see Setup note). No
`.click()` in the spec; entry is `focus()` plus keyboard only.

Result: **16/16 PASS** (F1–F10 flows, A0–A5 axe). Before the fixes
the same spec was 7 PASS / 9 FAIL; the 9 failures were the proven
blockers below, each fixed at root cause and re-run GREEN:

| Blocker (RED-proven) | Fix |
| --- | --- |
| PromptDialog/SaveSceneModal: Tab escaped the `aria-modal` dialog to the background; Escape dead unless focus was in the text input; dialog had no accessible name | Shared `useDialogKeyboard` hook (Escape anywhere + Tab trap) on both overlays; `aria-labelledby` to the title |
| PromptDialog validation error invisible to AT: no `role="alert"`, input had no `aria-invalid`/`aria-describedby` | Error `role="alert"` + describedby/invalid wiring |
| ConfirmDialog: opened with focus on `<body>`; Escape dead; Tab walked the background app | Initial focus to Cancel + same trap/Escape hook |
| Menus: Escape closed the menu but dropped focus to `<body>` | Escape returns focus to the trigger (APG) |
| Inspector entity-name input unlabeled (axe critical `label`) | `aria-label="Entity name"` |
| ComponentEditor scalar inputs unlabeled (Vec2/Color/number/string/bool/select/JSON) | `aria-label` per field (`<field> x`, …) |
| Command palette rows carried `aria-selected` on `role="button"` (axe critical `aria-allowed-attr`, x20 rows) | Removed the invalid attribute from `SearchResultRow` |

Axe findings after fixes (contrast ENABLED in the run; reported,
not disabled silently — the assertion filters only `color-contrast`
because the token debt is owned by TASK-32):

- Landing (full page): no critical/serious; color-contrast clean.
- Hierarchy panel: only color-contrast, 2 nodes (`.name`, `.id`) —
  the TASK-30 dim-text debt, TASK-32 scope.
- Inspector panel: only color-contrast, 4 nodes (`.entity-id-label`,
  three section titles `#a0aec0` on `#f0f2f5`, ratio ≈2.01) —
  TASK-32 scope. Non-blocking: `aria-allowed-role` minor ×5 on
  inspector section headers (`<header role="button">`; headers are
  keyboard-operable, so this is a role-choice finding only).
- PromptDialog / SaveSceneModal (open, scoped): clean including
  contrast.
- Command palette (open, scoped): only color-contrast, 19 nodes
  (row labels/paths, group labels, footer hints) — TASK-32 scope.
- Full-page `region` (landmarks) moderate ×28 was observed during
  probing; it is below the critical/serious gate and recorded here
  as a finding, not fixed in TASK-42.

Non-blocking findings from the automated runs (not fixed here):
palette Tab moves DOM focus to a row while the internal cursor
desyncs, and palette Escape drops focus to `<body>`; Add Component
search has no `aria-activedescendant` (keyboard path works via the
input handler); empty-name submit in Prompt/Save dialogs is blocked
by the disabled confirm button with no explanatory text (the
validator message path is reachable and now announced); components
created from empty (Sprite2D/Transform2D) carry no editable values,
so scalar field editing today only exists for loaded/authored
components; a bare `focus()` right after `load_scene_json` does not
select the entity (arrow keys do).

## Results

Human column stays NOT_RUN until the session described above runs.
Automated column is the 2026-12-12 production run summarized above.

| Flow | Automated | Human session | Notes |
| --- | --- | --- | --- |
| T0 welcome dismiss | NOT_RUN here (CP-1 in a11y-critical-paths covers skip-by-keyboard in dev profile) | NOT_RUN | Add via the session |
| T1 create scene | PASS (F3) | NOT_RUN | Dialog trap/Escape/name fixed |
| T2 add + rename entities | PASS (F1, F2) | NOT_RUN | TASK-30 treeview in real app |
| T3 hierarchy selection | PASS (F1) | NOT_RUN | |
| T4 add Sprite2D | PASS (F5) | NOT_RUN | |
| T5 inspector rename | PASS (F5) | NOT_RUN | Label fix included |
| T6 dialog Escape paths | PASS (F3, F7, F8) | NOT_RUN | ConfirmDialog was broken, fixed |
| T7 save + confirmation | PASS (F7) | NOT_RUN | Toast `role=status` in `aria-live=polite` stack |
| T8 command palette | PASS (F9) | NOT_RUN | Contrast debt ×19 reported |
| T9 reload + reopen | NOT_RUN here (covered by TASK-41/46 journeys) | NOT_RUN | Session step, not re-run in TASK-42 spec |
| T10 section collapse | NOT_RUN here (headers are `tabIndex=0` buttons by inspection) | NOT_RUN | Minor `aria-allowed-role` finding |
| Scalar field edit (seeded) | PASS (F6) | NOT_RUN | Seeded Transform2D; see honest scope note in the spec |

Session record (fill in): date · facilitator · participant profile
(not a contributor; occupation/experience in own words) · browser ·
profile label (production/devserver) · duration · findings → Backlog
references.
