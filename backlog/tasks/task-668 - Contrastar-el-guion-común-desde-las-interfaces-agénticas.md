---
id: TASK-668
title: Contrastar el guion común desde las interfaces agénticas
status: Done
assignee: []
created_date: '2026-12-28T09:38:59Z'
updated_date: '2026-12-28T11:36:56Z'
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
- [x] #1 Cada ruta compatible informa del progreso y primer tick distinto frente al mismo patrón. Conservar los resultados por separado.
- [x] #2 Una ruta sin capacidad o sin ejecutar queda identificada y sin victoria acreditada. Un resumen sin traza no demuestra igualdad de ticks.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO: el contraste por lotes se ejecutó en MCP/WebMCP/Code Mode con resultados separados y la primera divergencia nombrada (score@tick_token 14; final playing 3/4), sin victoria acreditada en ninguna ruta (AC1/AC2 del contraste: PASS). FAIL de las rutas agénticas atribuido con causa raíz: runtime.launch no honra el tick_dt 1/60 de sim-rules-v2-60hz (host a 0,1 s). Sucesora nominal creada: TASK-670. Evidencia: scripts/comparar-nivel3-agentico.mjs + target/comparar-agentico-668.json. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
