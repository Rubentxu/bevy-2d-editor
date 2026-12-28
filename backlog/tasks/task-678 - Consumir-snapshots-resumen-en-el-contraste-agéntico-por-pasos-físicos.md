---
id: TASK-678
title: Consumir snapshots resumen en el contraste agéntico por pasos físicos
status: To Do
assignee: []
created_date: '2026-12-28T12:40:50Z'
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
- [ ] #1 El contraste consume el snapshot de step en modo resumen para pasos intermedios conservando el recibo final completo y la parada al primer terminal.
- [ ] #2 Para n pasos consecutivos se evitan hasta n(n+1) visitas a entradas en estas dos llamadas, con huellas de cierre excluidas del recuento; resultado y primer desvío coinciden con el flujo anterior.
<!-- AC:END -->
