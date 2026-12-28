---
id: TASK-730
title: Atribuir marcadores de animación al actor y al mundo
status: Done
assignee: []
created_date: '2026-12-28T21:46:51Z'
updated_date: '2026-12-28T22:53:04Z'
labels:
  - r26
  - r26-b24
  - runtime
dependencies:
  - TASK-702
  - TASK-724
priority: medium
ordinal: 730000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b24 · P1 · fuentes: R26-27
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
PENDING_ANIMATION_MARKERS es thread-global por nombre; TASK-411 dejó residual animation fuera del World.

Propietario funcional: runtime. Alcance candidato: crates/editor-bevy/src/logic_evaluator.rs, crates/editor-bevy/src/preview_runtime.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-60, TASK-411, TASK-596, TASK-615.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/logic_evaluator.rs#L1722

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests lógica/animación con dos actores y dos worlds; Play/Player afectado.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crossing actor/clip/marker/tick identificado y consumido por dueño; World local.
- [x] #2 Dos actores con igual marker y dos mundos con ids similares no cruzan eventos; reinicio no conserva pendientes ajenos.
- [x] #3 Conservar observabilidad/trazas de causalidad existentes y semántica de clip.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; contenido en commit 300dea7 ya en origin/main (verificado por supervisor: diff vacío contra el commit verificado 7b37668 del worker en sus 5 ficheros; el commit pertenece a la sesión concurrente mcode-goal y lo barrió por el índice compartido). Marcadores de animación pendientes ahora con dueño (entidad/clip/secuencia) en recurso del World: dos actores o dos mundos ya no se cruzan consumos; consumo único por dueño en Play/preview/Player. Evidencia en worktree aislado: editor-bevy --lib 606 passed; integración focal 7/7 ok. NOT_RUN: WASM/navegador; archcheck-globals crashea igual en HEAD (preexistente). La divergencia de impulse de TASK-724 no se tocó.
<!-- SECTION:FINAL_SUMMARY:END -->
