---
id: TASK-517
title: Mantener identidad y orden de la apertura y cierre de Scene Assets
status: Done
assignee: []
created_date: '2026-12-26T18:07:18Z'
updated_date: '2026-12-26T19:43:09Z'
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
- [x] #1 Aperturas A/B con respuestas invertidas y cierre durante apertura mantienen coherencia entre documento, slot e historial, o devuelven un resultado explícito de cancelación.
- [x] #2 Delete A pendiente mientras se abre B nunca cierra B; fallo de close se observa y no se presenta como cierre confirmado.
- [x] #3 Guardar usa identidad del destino; pruebas del adaptador con promesas controladas y un caso real de dos assets en el testigo existente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y SCENE-ASSETS-CONTROLLER PASS 165 sobre 42f4b07. La epoca de TASK-494 impedia publicar documento cruzado pero apertura/cierre fuera de orden podian dejar activo el recurso equivocado. Tokens de sesion de apertura/cierre: solo la ultima intencion vigente manda y el cierre tardio no cierra lo abierto despues.
<!-- SECTION:FINAL_SUMMARY:END -->
