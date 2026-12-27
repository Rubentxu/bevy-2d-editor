---
id: TASK-619
title: Transformar cada fricción real en un caso pequeño reproducible
status: Done
assignee: []
created_date: '2026-12-27T20:16:39Z'
updated_date: '2026-12-27T21:16:23Z'
labels: []
dependencies:
  - TASK-599
  - TASK-609
priority: medium
ordinal: 619000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
QA-02 · Repetir crear, jugar, corregir y exportar con usuario y agente. Guardar primera evidencia, buscar duplicados y promover solo defectos repetibles.
laboratorio UX, muestras y CI
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-332, TASK-555, TASK-574, TASK-592
Continuidad.md y presupuesto por fase.
Fuente: Bevy-2D-R22-Rust.zip (QA-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Repetir las seis líneas de UX R13 y E-014 sobre la misma revisión. Capturar tiempo, acciones, espera, bloqueo y recuperación.
- [ ] #2 Por cambio correr la prueba focal y por integración las rutas baratas. Reservar GPU y campaña completa para cambios relevantes y candidatas.
- [ ] #3 Comparar tiempos fríos y calientes en misma máquina, reintentos y fallos reales. Un bloqueo no cuenta como éxito.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Seis líneas repetidas sobre la misma revisión (informe en docs/testing/task619-ux-loop-evidence.md): GUI crear/corregir/exportar PASS con efecto observado, GUI jugar PASS_SURFACE_ONLY (ticks NOT_RUN en GUI por diseño), E-014 PASS bloqueo+recuperación sin recargar; loop de agente PARTIAL. Tiempos frío/caliente misma máquina: GUI 18,9s→18,1s, agente ~0,30s; 0 reintentos. Fricción promovida F1 (caso rojo reproducible, nunca éxito): ningún subcomando público de agente emite .bsn (editor-scene-cli bsn-export exit 2; la emisión vive en editor-bevy/bsn_export, solo GUI + regenerador ignorado) — responsable lane game_build/BSN (TASK-598); verificado supervisor re-ejecutando scripts/task619-agent-loop.mjs (crear/jugar/corregir observables, exportar BLOCKED con causa). Commit 6903982. Condición: cablear task619-ux-loop.spec.ts en la sucesora de inventario. NOT_RUN: ticks GUI, WebMCP Chrome 151, frío con rebuild.
<!-- SECTION:FINAL_SUMMARY:END -->
