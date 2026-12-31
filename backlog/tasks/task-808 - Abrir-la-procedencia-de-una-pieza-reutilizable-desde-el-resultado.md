---
id: TASK-808
title: Abrir la procedencia de una pieza reutilizable desde el resultado
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-31T14:10:58Z'
labels:
  - estudios-2d
  - procedural
  - agent-first
dependencies:
  - TASK-785
references:
  - frontend/src/components/GalleryPanel.tsx
  - frontend/src/components/ChangeWorkbenchPanel.tsx
  - crates/editor-application/src/extension/generator/character_blueprint.rs
priority: medium
ordinal: 808000
workflow_history:
  - at: '2026-12-29T10:46:10Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La misma instancia puede provenir de una receta o de un recurso editado. El usuario y el agente necesitan reconocer qué se puede regenerar y qué se personalizó.

Reutilizar TASK-215, TASK-219, TASK-228, TASK-232, TASK-239, TASK-597. Punto de entrada en frontend/src/components/GalleryPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde una instancia obtener referencia al prefab o asset, blueprint o receta cuando existan, generador y kit con versión. Abrir la fuente sin reemplazar overrides.
- [ ] #2 Contrastar la consulta de procedencia con el recibo del agente y el artefacto materializado. Resolver conflictos por identidad y versión, sin crear un segundo registro ni exigir todos los niveles LEGO.
- [ ] #3 Si falta una dependencia, señalarla por identidad. Una edición manual no se atribuye al generador y cambiar de vista no regenera ni escribe.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-31T06:18:08Z

---

Claim mcode-goal on mcode/task-808 (worktree /var/tmp/mcode-808) for TASK-808 AC1-3. Reusing TASK-215/219/228/232/239/597; entry GalleryPanel.tsx. No push.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 81477c977c9c tree 5b9a131ab7d5; closed via scripts/backlog-close.mjs 2026-12-31. Integrated TASK-808 on origin/main (base 6cebd8d): editor-model provenance read-model + character_provenance808 contrast + GalleryPanel provenance block from generated result + task808 spec wired into full serial cohort (union re-measured 227 via configProjects). Focal re-execution on rebased tree: editor-model provenance 3/3, character_provenance808 4/4, GUI task808 1/1 on own port 53808 (persisted rig deep-equal after opening source; no regen/write), tsc clean. Gates: quick PASS, contracts PASS at HEAD 81477c977c9c tree 5b9a131ab7d5 (contracts attempt 4 after own prettier fix in GalleryPanel; a1 EAGAIN parallel-sandbox flake with 5 orphans cleaned, a2 code_mode data_plan timeout flake passing isolated, a3 stopped only at prettier); OpenSandbox lane REAL PASS 16/16 executed (generators 5 + code_mode 11, RUST_TEST_THREADS=1 in a4; a3 also recorded PASS executed=16 before prettier stop). Honest limits: browser leg shows the stamped origin chain from the generated result with no new WASM export; manual-edit non-attribution is declared per-field in the native rig read-model, not probed in browser; opening the source re-previews with schema-default drafts (TASK-785 behavior) while the persisted instance origin/fingerprint stays unchanged.
<!-- SECTION:FINAL_SUMMARY:END -->
