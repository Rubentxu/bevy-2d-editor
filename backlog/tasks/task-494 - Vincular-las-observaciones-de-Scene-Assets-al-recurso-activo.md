---
id: TASK-494
title: Vincular las observaciones de Scene Assets al recurso activo
status: Done
assignee: []
created_date: '2026-12-26T14:04:49Z'
updated_date: '2026-12-26T14:23:01Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: medium
type: task
ordinal: 494000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
UI-R11-D: scene-assets-controller.ts:151–155,189–206,235; useSceneAssets.ts:125–134. Reset no invalida read ni establece generación de documento. Usar época de asset activo y causa tipada; conservar catálogo independiente. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-E y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Log pendiente al cerrar y aperturas A/B invertidas nunca publican documento o log de un asset que ya no es activo.
- [x] #2 Vacío conocido, error y ausencia se distinguen sin inspeccionar texto; catálogo sano no borra diagnóstico de instancias.
- [x] #3 Prueba determinista de controlador conserva los seis órdenes ya probados y recuperación sin reconsultas innecesarias.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y SCENE-ASSETS-CONTROLLER PASS 115 aserciones sobre 1482678. Sonda reproducida: una lectura de log retrasada sobrevivía al reset/cierre y republicaba el documento cerrado. Epoca de documento monotona con token rechequeado antes de publicar; ausencia como causa tipada sin fetch; catalogo/instances intactos en begin/end. Cableado React cubierto por tipos y controlador, no montado en runtime: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
