---
id: TASK-149
title: >-
  SPIKE: semantica de matching para sensores posicionales
  (collision/proximity/target_tag)
status: In Progress
assignee: []
created_date: '2026-12-16T16:02:01Z'
updated_date: '2026-12-16T17:21:46Z'
labels:
  - spike
  - logic
  - gameplay
dependencies: []
priority: medium
ordinal: 149000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: P3 del informe clasificado EXPERIMENTO por goldfish. sensor.collision siempre 0 y sensor.proximity devuelve constante (confirmado literal en codigo, sin rama por modo); la receta compara 2.0 < 2.0. Antes de implementar: definir matching por target_tag (la escena no tiene tags hoy), que sensor/propiedad usa cada nodo, coste de deteccion por frame en preview, y compatibilidad con recetas builtin existentes. Salida: decision documentada + prototipo minimo si procede; NO implementar completo en esta tarea.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Documento de decision con semantica de matching, coste y compatibilidad
- [ ] #2 Prototipo o spike ejecutable que detecte proximidad/colision en la demo, o evidencia de por que no
<!-- AC:END -->
