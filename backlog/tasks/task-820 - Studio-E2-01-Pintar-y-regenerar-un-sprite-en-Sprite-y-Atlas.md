---
id: TASK-820
title: Studio E2-01 | Pintar y regenerar un sprite en Sprite y Atlas
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-31T17:20:02Z'
updated_date: '2027-01-01T06:01:17Z'
labels:
  - studio-nativo
  - studio-e2-01
dependencies:
  - TASK-818
  - TASK-798
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - frontend/src/components/SpriteStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/studio-consolidacion/prototipos/index.html#arte
  - docs/studio-consolidacion/paridad/E2-01.md
priority: medium
ordinal: 820000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en sprites. Abrir la fuente desde la selección de Escena en E2. Usar sprite.compose_export y mantener las herramientas de atlas en este espacio.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y fuente y comparación de píxeles por cuadro. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En dos cuadros y dos capas, pintar sobre el segundo y alternar visibilidad actualiza vista y PNG compuesto sin descarga manual. El primero sigue igual.
- [ ] #2 Cancelar una pincelada no crea cambios. Confirmarla, deshacer y rehacer conserva capas, transparencia y selección. Reabrir recupera fuente y PNG coherentes.
- [ ] #3 Control negativo. Una fuente rota o no editable señala la ruta y deja el último PNG válido intacto. Un derivado solo no se presenta como fuente multicapa.
- [ ] #4 En la celda 24 pintar un píxel fuera del dibujo. Ocultar el retoque, borrarlo y deshacer devuelve exactamente los píxeles esperados sin alterar la celda 25 ni la fuente original.
- [ ] #5 Verificar en la revisión candidata las filas activas de E2-01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar fuente y comparación de píxeles por cuadro y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
- [ ] #3 Aplicar ACEPTACION.md al tramo nativo indicado, con teclado, ratón, foco y escalado. Comparar valores antes, después y tras reabrir. El HTML solo orienta el diseño.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T05:08:14Z

---

Claim on branch mcode/task-820 (base f07a193=origin/main B01-B05+E1-01) in isolated worktree /var/tmp/mcode-820. Reserve: wasm_sprite_studio/AtlasStudioPanel + SpriteStudioPanel + sprite/atlas domain + sprite_cli/atlas_sprite service (ops 798/799 in main). Blocked lanes untouched: play-window studio.rs/studio_ui.rs (E1-02 mcode-818), loader/game_plan (B04), playtest_app (TASK-816). No push, no close.

---

created: 2027-01-01T06:01:17Z

---

Evidence E2-01 on branch mcode/task-820 (claim 850201d, feat 2d9f41d, tests 5a60566, base f07a193=origin/main). No push, no close; AC boxes left unchecked for the independent verifier.

What changed (reserve only): editor-model sprite.rs (derived_only flag, skip-if-false byte-compat; SpriteSession apply_stroke/preview_stroke single-entry buffered strokes); editor-application sprite_cli.rs (regenerate_sprite_frame reusing TASK-798 guarded-load/atomic-write/read-back helpers extracted from compose_export, whose behavior is unchanged) + scene-cli sprite-regenerate (--ops-file typed SpriteOp JSON, no new passport like sprite-batch); wasm_sprite_studio (stroke preview/commit bridge fns, duplicate/move layer) + engine-bridge wrappers; SpriteStudioPanel (buffered stroke with Rust preview, commit-once on release, cancel on pointercancel/capture-loss/blur, eyedropper Pick, palette auto-pencil + active border, layer Dup/up/down, derived-source badge). Untouched: play-window studio.rs/studio_ui.rs (TASK-818), loader/game_plan (B04), playtest_app (TASK-816).

Evidence by criterion (candidate 5a60566; bld rust, CARGO_TARGET_DIR=/var/tmp/mcode-820/target, TMPDIR=/var/tmp/mcode-820-tmpdir):
- AC1 PASS service+CLI+web: sprite_regenerate_820 (2 frames/2 layers, paint frame1 + hide base -> PNG decodes to oracle flatten, pixels_hash/revisions verified, frame0 byte-identical) + playwright task820 AC1 test (flatten/canvas update with no export step).
- AC2 PASS domain+web: sprite_studio_stroke (preview/cancel leaves doc+history+revision+selection identical; commit = ONE history entry; undo/redo exact) + playwright AC2 (capture-loss cancel doc-identical; one Undo reverts whole stroke; layer/frame selection preserved). Escape is NOT stroke-cancel: StudioWindow owns it as guarded-leave key (existing contract); cancel paths are pointercancel/lostcapture/blur.
- AC3 PASS service; badge render NOT_RUN in browser: broken sidecar -> InvalidInput naming the sidecar path, missing -> OriginMissing(path), stale -> RevisionConflict, invalid op -> InvalidInput; last-valid PNG bytes and sidecar untouched in every case (asserted). derived_only: sheet import true (sidecar roundtrip), authored + legacy no-field sidecars false with byte-identical serialization; regenerate outcome reports flag + layers_per_frame.
- AC4 PASS domain+service+web legs: model retouch sequence (paint outside drawing, hide, erase, undo x3 -> exact pixels; neighbour frame and base layer untouched at every step), service sheet-cell isolation, playwright hide/erase/undo leg. Literal native 160x128 celdas 24/25 fixture NOT_RUN (TASK-818 lane).
- AC5 OPEN per its own rule: matrix below; every native-window leg NOT_RUN (below), so the criterion stays open for those legs.

Matrix E2-01 (20 rows) on 5a60566:
INT-E2-01 PASS service/web legs, native NOT_RUN. UI-T01 NOT_RUN (native clip explorer, 818 lane). UI-T02 PARTIAL (web absolute frame index PASS; native wrap strip NOT_RUN). UI-T03 PARTIAL (web checker+zoom and exact PNG PASS; 160x128 native fixture NOT_RUN). UI-T04 NOT_RUN (native atlas inspector; panel shows plan only). UI-T05 PASS web (auto-pencil, 2px active border, exact color), native NOT_RUN. UI-T06 PASS web+domain (11 continuous px, next frame intact), native NOT_RUN. UI-T07 PASS (domain AC4 sequence + web erase/undo, source color exact). UI-T08 PASS web visibility (hide keeps data, re-show restores flatten); native pivot-tool leg NOT_RUN. UI-T09 PARTIAL (canvas+thumb PASS; atlas stale->refresh PASS via task765 rerun 3/3 on candidate; native scene projection NOT_RUN, B04 lane).
REF-ASE-01 PASS (web drag-out + service). REF-ASE-02 PASS (web 8x paints exactly (3,4)). REF-ASE-03 PASS domain (enclosed 3x3 fill = 9 px, new test). REF-ASE-04 PASS domain+web. REF-ASE-05 PASS (existing flatten contract tests + service visibility regenerate + web opacity via 763 rerun). REF-ASE-06 PASS web (duplicate/move/reopen persists) + domain layer CRUD. REF-ASE-07 PASS domain symmetry (existing) + web mirror (763 rerun). REF-ASE-08 PARTIAL (domain tags PASS existing; no tags UI exposed, NOT_RUN UI leg). REF-ASE-12 PARTIAL (domain selection PASS existing+new stroke test; no selection-tool UI, NOT_RUN). REF-ASE-13 PASS web eyedropper exact RGB, native NOT_RUN.

Runs (exact): cargo focal set 86 passed / 0 failed across 9 suites (editor-model sprite_studio+sprite_studio_stroke+atlas_packing+atlas_derivatives; editor-application sprite_compose_export+sprite_cli+sprite_regenerate_820+sprite_studio_command+atlas_case_799) + editor-bevy atlas_studio_command 2/2 + wasm_sprite_studio lib 2/2; playwright task820 5/5, task763 3/3 (AC2 rerun after building editor-scene-cli dep binary; AC3 mid-stroke poll adapted to buffered semantics: preview asserted on canvas + doc-untouched asserted, final-pixel asserts unchanged and capture-loss now also asserts whole-stroke discard), task765 3/3; tsc --noEmit clean; eslint-ratchet OK 0 new; clippy 0 warnings on changed lines (pre-existing sprite.rs warnings untouched). Release wasm rebuilt via tools/wasm-build ensure.

Integration notes: no passport added (CLI-only like sprite-batch; CAPABILITIES 139 and served-86 pins untouched, sprite.compose_export contract unchanged); compose_export refactor guarded by 798 tests green; derived_only skip-if-false keeps every pre-existing sidecar revision byte-identical; TASK-818 still off main (expected additive rebase, disjoint files). NOT_RUN express: native Bevy window pointer/keyboard/focus/scaling legs (818 reserve; headless sandbox, no live window), UI-T01/UI-T04 wholly, web selection-tool and tags UI legs, derived badge browser render, literal celda-24/25 native fixture. Revert: git revert 5a60566 2d9f41d (claim board-only). Tmpdirs: /var/tmp/mcode-820 (worktree+target), /var/tmp/mcode-820-tmpdir (TMPDIR, clippy-820.txt). One stray snapshot PNG from an aborted unscoped playwright run was removed (own artifact, frontend/tests/keyboard-shortcuts.spec.ts-snapshots/).

---
<!-- COMMENTS:END -->
