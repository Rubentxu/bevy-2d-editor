---
id: TASK-511
title: Separar intención de navegación de lecturas y tokens de capacidad lógica
status: In Progress
assignee: []
created_date: '2026-12-26T18:06:26Z'
updated_date: '2026-12-26T18:25:59Z'
labels:
  - deuda-tecnica
  - r12-backlog
  - area:frontend
  - clase:task
  - oleada:r12-backlog
dependencies: []
priority: high
type: task
ordinal: 511000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
engine-bridge y useLogicGraph comparten datos/salud, pero sonda muestra lectura ordinaria invalida apertura pendiente y token de otra capacidad puede publicarse. Dueño de intención de escritura/navegación distinto de lector, token ligado a key y época. Evidencia y alcance completo: paquete Bevy-2D-R12-backlog.zip, plan.md apartado R12-H y anexos del area. Auditoria sobre revision posterior a R11 (TASK-490..503 Done).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Lectura/poll durante apertura no invalida la intención; tras completar sólo se publica recurso activo correcto.
- [ ] #2 Token de otra capacidad/época no es aceptado; conexión nueva y fallo reciente no se borran por resultado viejo.
- [ ] #3 Dos consumidores siguen single-flight; medir llamadas y conservar escenario E-014 con efecto real en navegador.
<!-- AC:END -->
