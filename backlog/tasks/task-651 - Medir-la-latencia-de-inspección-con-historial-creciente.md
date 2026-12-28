---
id: TASK-651
title: Medir la latencia de inspección con historial creciente
status: To Do
assignee: []
created_date: '2026-12-28T09:36:16Z'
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
- [ ] #1 La base registra coste y recibo final con datos constantes. El mismo caso sirve para comparar el resumen posterior.
- [ ] #2 Cambiar de perfil o de cinta invalida la comparación. Los tiempos de pared quedan fuera de quick.
<!-- AC:END -->
