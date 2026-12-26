---
id: TASK-517
title: Mantener identidad y orden de la apertura y cierre de Scene Assets
status: In Progress
assignee: []
created_date: '2026-12-26T18:07:18Z'
updated_date: '2026-12-26T19:36:48Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: medium
type: task
ordinal: 517000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
useSceneAssets.ts:142–181,237–240,281–290 protege publicación pero no prueba orden de mutaciones del slot backend; vuelve a leer un body y el delete usa closure de activeAssetId. Caracterizar primero integración, extender el epoch existente al dueño del documento, sin nuevo store. Conservar el reset del log ya corregido. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-N y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Aperturas A/B con respuestas invertidas y cierre durante apertura mantienen coherencia entre documento, slot e historial, o devuelven un resultado explícito de cancelación.
- [ ] #2 Delete A pendiente mientras se abre B nunca cierra B; fallo de close se observa y no se presenta como cierre confirmado.
- [ ] #3 Guardar usa identidad del destino; pruebas del adaptador con promesas controladas y un caso real de dos assets en el testigo existente.
<!-- AC:END -->
