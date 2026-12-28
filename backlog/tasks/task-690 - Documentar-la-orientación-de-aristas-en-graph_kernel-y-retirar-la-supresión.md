---
id: TASK-690
title: Documentar la orientación de aristas en graph_kernel y retirar la supresión
status: To Do
assignee: []
created_date: '2026-12-28T12:42:56Z'
labels:
  - editor-model
  - r25
  - r25-20
dependencies: []
priority: low
ordinal: 690000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-20 · crates/editor-model/src/graph_kernel.rs:426-537 contiene explicaciones contradictorias y supresión de código muerto pese a usos en graph_kernel/scene_asset_dialect.rs:601,693. Conservar el algoritmo activo documentando la orientación.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se conserva el algoritmo activo de graph_kernel documentando la orientación de la arista con un ejemplo (A→B→C: rechazar C→A, admitir A→C).
- [ ] #2 La supresión de código muerto se elimina solo en las configuraciones que usan el algoritmo.
<!-- AC:END -->
