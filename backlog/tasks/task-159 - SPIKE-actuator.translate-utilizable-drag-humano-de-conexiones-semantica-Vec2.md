---
id: TASK-159
title: >-
  SPIKE: actuator.translate utilizable (drag humano de conexiones + semantica
  Vec2)
status: In Progress
assignee: []
created_date: '2026-12-16T16:03:13Z'
updated_date: '2026-12-16T17:21:47Z'
labels:
  - spike
  - logic
dependencies: []
priority: medium
ordinal: 159000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.13 (goldfish EXPERIMENTO). actuator.translate exige un Vec2 que ningun sensor produce y la GUI muestra 'This node type has no editable fields' (F-10); ademas el drag sintetico de conexiones fallo 0 aristas en 2 intentos (pendiente de humano). Spike: (1) probar drag de conexiones con entrada humana real o equivalente fiable; (2) definir de donde sale el Vec2 (campos editables en el nodo o sensor adecuado); (3) prototipo que mueva una entidad con translate en Play. Salida: decision viable/no viable con evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Evidencia de drag de conexiones (humano o equivalente) creando una arista
- [ ] #2 Decision documentada sobre campos Vec2 del nodo o sensor necesario
<!-- AC:END -->
