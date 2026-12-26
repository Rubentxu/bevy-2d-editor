---
id: TASK-472
title: Conservar la selección tras rechazar una creación o un borrado
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:21Z'
updated_date: '2026-12-26T09:51:55Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: high
type: task
ordinal: 472000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-D · TASK-97, TASK-340, TASK-358, TASK-363. useSceneHandlers y SceneStateController. Revisar rechazo-entidades.patch y coordinar con R8-B. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado D y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Rechazar creación, borrado individual o lote deja la selección intacta y produce un único aviso
- [ ] #2 No solicitar foco para un alta rechazada. Comprobar la entidad del documento en respuestas sin error pero sin efecto
- [ ] #3 En éxito se conservan selección, foco visible, Undo y Redo desde teclado y menú. Verificar también un lote
<!-- AC:END -->
