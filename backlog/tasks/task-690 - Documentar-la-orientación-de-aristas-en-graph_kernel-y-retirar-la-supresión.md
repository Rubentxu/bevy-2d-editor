---
id: TASK-690
title: Documentar la orientación de aristas en graph_kernel y retirar la supresión
status: Done
assignee: []
created_date: '2026-12-28T12:42:56Z'
updated_date: '2026-12-28T13:46:50Z'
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
- [x] #1 Se conserva el algoritmo activo de graph_kernel documentando la orientación de la arista con un ejemplo (A→B→C: rechazar C→A, admitir A→C).
- [x] #2 La supresión de código muerto se elimina solo en las configuraciones que usan el algoritmo.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Orientación de arista documentada con el ejemplo A→B→C (rechazar C→A, admitir A→C) sobre el algoritmo activo intacto, eliminados los comentarios contradictorios y el #[allow(dead_code)] (sin configuración que deje el helper muerto). Evidencia: test would_create_cycle_chain_orientation... verde reverificado (4 passed en el filtro) y cargo check sin avisos del helper. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
