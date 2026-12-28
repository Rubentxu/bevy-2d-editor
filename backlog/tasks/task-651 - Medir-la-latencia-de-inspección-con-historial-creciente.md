---
id: TASK-651
title: Medir la latencia de inspección con historial creciente
status: Done
assignee: []
created_date: '2026-12-28T09:36:16Z'
updated_date: '2026-12-28T11:48:56Z'
labels:
  - r24
  - r24-17b
  - rendimiento
dependencies: []
priority: medium
ordinal: 651000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-17b · La observación puede dominar el tiempo de una sesión interactiva.
Medir en release 60 y 3600 avances unitarios con inspección. Separar simulación, huella y serialización. Registrar calentamiento, repeticiones, p50, p95 y entradas recorridas.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:367
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La base registra coste y recibo final con datos constantes. El mismo caso sirve para comparar el resumen posterior.
- [x] #2 Cambiar de perfil o de cinta invalida la comparación. Los tiempos de pared quedan fuera de quick.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Harness #[ignore] task651_inspect_cost_measurement (semilla 0x651017B500000001, cintas 60/3600): a 3600 fingerprint_p50=26.3us (3600 entradas), inspect_p50=260us, serial 2.6us plano; final_hash f3603950... reutilizable por TASK-654. Supervisor reprodujo la corrida release con cifras coincidentes; gemelo rápido 1 passed/1 ignored. El reloj vive solo tras --ignored. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
