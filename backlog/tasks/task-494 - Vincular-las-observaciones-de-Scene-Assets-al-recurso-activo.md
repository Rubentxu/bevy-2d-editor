---
id: TASK-494
title: Vincular las observaciones de Scene Assets al recurso activo
status: In Progress
assignee: []
created_date: '2026-12-26T14:04:49Z'
updated_date: '2026-12-26T14:17:26Z'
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
- [ ] #1 Log pendiente al cerrar y aperturas A/B invertidas nunca publican documento o log de un asset que ya no es activo.
- [ ] #2 Vacío conocido, error y ausencia se distinguen sin inspeccionar texto; catálogo sano no borra diagnóstico de instancias.
- [ ] #3 Prueba determinista de controlador conserva los seis órdenes ya probados y recuperación sin reconsultas innecesarias.
<!-- AC:END -->
