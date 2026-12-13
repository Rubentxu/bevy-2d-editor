---
id: TASK-73
title: Seccion LogicBinding visible y editable en entidades directas
status: In Progress
assignee: []
created_date: '2026-12-13T08:40:01Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 73000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX: no hay seccion Logic Bindings en entidades directas (solo instancias); TASK-60 hizo que spawn_entity de autoria parseara editor.LogicBinding, pero la superficie de inspector no la expone para entidades directas, asi que el circuito marcador->logica no se puede montar por GUI en el caso principal. Relacionado: TASK-67 (editor de field_values).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una entidad directa con Sprite2D puede ver y editar su LogicBinding desde el inspector (crear/asignar grafo si el backend lo permite por esa via)
- [ ] #2 El binding creado por GUI se evalua en preview igual que el de instancias (sensor/actuador disparan)
- [ ] #3 Si la UI decide no soportarlo en directas, el inspector lo explica en texto en lugar de ocultar la seccion en silencio
<!-- AC:END -->
