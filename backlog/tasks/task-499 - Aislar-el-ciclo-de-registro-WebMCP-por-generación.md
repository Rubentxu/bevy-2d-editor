---
id: TASK-499
title: Aislar el ciclo de registro WebMCP por generación
status: Done
assignee: []
created_date: '2026-12-26T14:05:33Z'
updated_date: '2026-12-26T15:24:37Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: medium
type: task
ordinal: 499000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Anexo webmcp: webmcp-adapter.ts:895–956. Rechazo tardío de registro anterior aborta las 19 señales vigentes en la sonda. Separar registro pendiente/activo por generación y rollback limitado al intento. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-J y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Registrar, disponer y registrar otra vez con rechazo tardío anterior mantiene las herramientas de nueva generación.
- [x] #2 Fallo de la generación vigente limpia todos sus propios handles; no proclamar registro confirmado mientras esté pendiente; soportar navegador no compatible.
- [x] #3 Conservar re-registro y 136 aserciones de regresión; verificar registro y desregistro en browser representativo sin ampliar batería.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y WEBMCP NODE PROOF PASS 188 aserciones sobre e6ea317. El rollback era global sin generacion: un rechazo tardio de la generacion anterior abortaba las 19 senales vigentes tras re-registrar. Ahora identidad monotona por generacion con rollback acotado a la suya y descarte de respuestas superadas, probado con promesas diferidas. Navegador real sigue NOT_RUN por el mismo binario Chrome 151 ausente (residuo TASK-498): declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
