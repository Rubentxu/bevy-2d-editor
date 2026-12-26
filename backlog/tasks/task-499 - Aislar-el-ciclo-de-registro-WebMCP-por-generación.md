---
id: TASK-499
title: Aislar el ciclo de registro WebMCP por generación
status: In Progress
assignee: []
created_date: '2026-12-26T14:05:33Z'
updated_date: '2026-12-26T15:19:53Z'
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
- [ ] #1 Registrar, disponer y registrar otra vez con rechazo tardío anterior mantiene las herramientas de nueva generación.
- [ ] #2 Fallo de la generación vigente limpia todos sus propios handles; no proclamar registro confirmado mientras esté pendiente; soportar navegador no compatible.
- [ ] #3 Conservar re-registro y 136 aserciones de regresión; verificar registro y desregistro en browser representativo sin ampliar batería.
<!-- AC:END -->
