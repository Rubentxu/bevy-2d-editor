---
id: TASK-668
title: Contrastar el guion común desde las interfaces agénticas
status: To Do
assignee: []
created_date: '2026-12-28T09:38:59Z'
labels:
  - paridad
  - r24
  - r24-15b
dependencies:
  - TASK-667
priority: medium
ordinal: 668000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-15b · Una prueba de transporte no acredita el resultado de una partida.
Consumir el guion del nivel 3 por lotes desde MCP, WebMCP y Code Mode con sus adaptadores actuales. Registrar por ruta la revisión ejecutada y la evidencia disponible.
Antecedentes TASK-628
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:708
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cada ruta compatible informa del progreso y primer tick distinto frente al mismo patrón. Conservar los resultados por separado.
- [ ] #2 Una ruta sin capacidad o sin ejecutar queda identificada y sin victoria acreditada. Un resumen sin traza no demuestra igualdad de ticks.
<!-- AC:END -->
