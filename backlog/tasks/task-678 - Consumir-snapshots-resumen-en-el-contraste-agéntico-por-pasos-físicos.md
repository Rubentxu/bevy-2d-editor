---
id: TASK-678
title: Consumir snapshots resumen en el contraste agéntico por pasos físicos
status: Done
assignee: []
created_date: '2026-12-28T12:40:50Z'
updated_date: '2026-12-28T13:26:48Z'
labels:
  - comparadores
  - r25
  - r25-08
dependencies: []
priority: medium
ordinal: 678000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-08 · scripts/comparar-nivel3-agentico.mjs:328-350 pide step e inspect completos por cada paso físico; runtime_service.rs:997 calcula la huella salvo summary (TASK-654). Consumir el snapshot de step en modo resumen para pasos intermedios.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El contraste consume el snapshot de step en modo resumen para pasos intermedios conservando el recibo final completo y la parada al primer terminal.
- [x] #2 Para n pasos consecutivos se evitan hasta n(n+1) visitas a entradas en estas dos llamadas, con huellas de cierre excluidas del recuento; resultado y primer desvío coinciden con el flujo anterior.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El contraste pide summary:true en pasos intermedios (interactivas y planes de Code Mode), recibo final completo y parada en terminal; registro hash_visits con evitadas = n(n+1). Evidencia: corrida del supervisor exit 0 con evitadas 205662 (mcp/webmcp) y 241230 (code mode) reproducidas, paridad complete y victoria acreditada en las tres rutas. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
