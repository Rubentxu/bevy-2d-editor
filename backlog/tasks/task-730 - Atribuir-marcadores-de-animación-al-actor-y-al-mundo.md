---
id: TASK-730
title: Atribuir marcadores de animación al actor y al mundo
status: To Do
assignee: []
created_date: '2026-12-28T21:46:51Z'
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
- [ ] #1 Crossing actor/clip/marker/tick identificado y consumido por dueño; World local.
- [ ] #2 Dos actores con igual marker y dos mundos con ids similares no cruzan eventos; reinicio no conserva pendientes ajenos.
- [ ] #3 Conservar observabilidad/trazas de causalidad existentes y semántica de clip.
<!-- AC:END -->
