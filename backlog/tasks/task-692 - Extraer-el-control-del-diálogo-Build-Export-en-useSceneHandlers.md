---
id: TASK-692
title: Extraer el control del diálogo Build/Export en useSceneHandlers
status: To Do
assignee: []
created_date: '2026-12-28T12:43:16Z'
labels:
  - frontend-build
  - r25
  - r25-22
dependencies: []
priority: medium
ordinal: 692000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-22 · frontend/src/hooks/useSceneHandlers.ts:1085,1672,2500 mezcla guardado, empaquetado y navegación; en :1774 un fallo de Export se anuncia como Build. Extraer primero el control del diálogo con modo Build o Export.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El control del diálogo se extrae con modo Build o Export distinguido y una respuesta tras cancelación no reabre el diálogo.
- [ ] #2 Título y recuperación de cada modalidad comprobados (un fallo de Export ya no se anuncia como Build), con guardado y navegación fuera del cambio.
<!-- AC:END -->
