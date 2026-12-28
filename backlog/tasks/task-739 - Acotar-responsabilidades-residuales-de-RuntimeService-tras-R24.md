---
id: TASK-739
title: Acotar responsabilidades residuales de RuntimeService tras R24
status: Done
assignee: []
created_date: '2026-12-28T21:48:32Z'
updated_date: '2026-12-28T23:28:35Z'
labels:
  - r26
  - r26-b50
  - runtime
dependencies:
  - TASK-702
  - TASK-734
priority: medium
ordinal: 739000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b50 · P1 · fuentes: R26-07, R26-10, PILOTO-SRP
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
653 ya separó lectura/ejecución y 686 presupuesto/stop_reason; caracterizar responsabilidades restantes de sesión/lifecycle/observación, no repetir.

Propietario funcional: runtime. Alcance candidato: crates/editor-bevy/src/runtime_service.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-653, TASK-654, TASK-686.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/runtime_service.rs#L1
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/runtime_service.rs#L2310

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests runtime_inspect627/runtime_batch628 y contrato SDK/headless; medir coste si cambia.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Inventario de símbolos y ownership; extraer solo seams residuales probados con razón de cambio distinta, conservar servicio compuesto.
- [x] #2 Resultados y serialización presupuesto, limit y stop_reason permanecen exactos; snapshots y sesiones sin full tape adicional.
- [x] #3 Pruebas pure/cohort donde aplicable; no mover código solo por tamaño o reabrir 653/686.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 7ebd488 (candidato 88575e8 de worktree aislado vía índice temporal; merge-tree limpio). RuntimeService queda como servicio compuesto (lifecycle/sesión/guards/handlers/dispatch) con 5 seams extraídos verbatim: params, fingerprint, observation, receipts, launch. Evidencia: baseline y post runtime_inspect627 30 passed, runtime_batch628 3 passed (boundaries 9999/10000/10001), 9 tests puros nuevos, doctests 3 passed. NOT_RUN: gates PipelineK y suite --workspace (verificación focal proporcional según ficha).
<!-- SECTION:FINAL_SUMMARY:END -->
