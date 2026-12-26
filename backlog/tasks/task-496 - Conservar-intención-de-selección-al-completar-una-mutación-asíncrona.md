---
id: TASK-496
title: Conservar intención de selección al completar una mutación asíncrona
status: In Progress
assignee: []
created_date: '2026-12-26T14:05:07Z'
updated_date: '2026-12-26T14:48:29Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:frontend
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: medium
type: task
ordinal: 496000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
UI-R11-F: useSceneHandlers.ts:1119–1133,1188–1215. Hipótesis: finalizar mutación borra selección nueva o roba foco. Caracterizar primero; si serialización lo impide, no refactorizar. Mantener verificación documental de TASK-472. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-G y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Promesas diferidas: borrar A, seleccionar B, confirmar A conserva B; crear y cambiar foco no lo roba.
- [ ] #2 Rechazo preserva selección; selección múltiple elimina exclusivamente ids realmente borrados.
- [ ] #3 Si efecto no es alcanzable, registrar evidencia reproducible y no cambiar código; si lo es, unificar actualización semántica y probar recorrido de producto.
<!-- AC:END -->
