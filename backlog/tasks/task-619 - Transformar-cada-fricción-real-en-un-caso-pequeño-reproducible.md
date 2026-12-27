---
id: TASK-619
title: Transformar cada fricción real en un caso pequeño reproducible
status: To Do
assignee: []
created_date: '2026-12-27T20:16:39Z'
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
