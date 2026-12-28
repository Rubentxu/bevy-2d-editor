---
id: TASK-672
title: Resolvedor común de escenas por ID, ruta y alias en Play, Build y Export
status: To Do
assignee: []
created_date: '2026-12-28T12:39:50Z'
labels:
  - frontend-resolucion
  - r25
  - r25-02
dependencies: []
priority: high
ordinal: 672000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-02 · frontend/src/services/build-export-handoff.ts:327 y play-window-handoff.ts:196 mezclan ID, ruta, nombre y fichero en una búsqueda; Build depende del orden de entrada (connascence de orden y significado). Un resolvedor común del proyecto.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Resolvedor común del proyecto con orden documentado ID exacto, ruta exacta y alias único, rechazando colisiones entre candidatos de la misma categoría.
- [ ] #2 Verificar A/B y B/A en Play, Build y Export con paridad frente al resolvedor de Rust; la selección manual válida se mantiene.
<!-- AC:END -->
