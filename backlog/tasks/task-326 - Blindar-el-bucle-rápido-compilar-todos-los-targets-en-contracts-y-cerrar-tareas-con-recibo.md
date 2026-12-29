---
id: TASK-326
title: >-
  Blindar el bucle rápido: compilar todos los targets en contracts y cerrar
  tareas con recibo
status: Done
assignee: []
created_date: '2026-12-24T19:27:25Z'
updated_date: '2026-12-25T09:19:43Z'
labels:
  - audit-2026-12-r2
  - testing
  - area:testing
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - pipelines/gates/contracts.pipeline.kts
  - pipelines/ci/quick.pipeline.kts
priority: high
type: enhancement
ordinal: 326000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Las 49 tareas TASK-275..323 se cerraron como Done sin ninguna nota de evidencia (0 de 49 tienen texto tras sus criterios; 198 de las 274 anteriores sí) y main acumuló 2 errores de compilación y 2 tests rojos sin que nadie lo viera. Causa: quick solo ejecuta editor-model --lib; contracts no compila los tests de integración de editor-application (335) ni de editor-bevy (414), que solo viven en el gate completo; y cerrar una tarea no exige evidencia. El repo ya tiene recibos ligados a HEAD+árbol (TASK-296, target/pipeline-receipts/quick.json) y selection.mjs cableado solo como impresión (TASK-298).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Un stage de contracts type-checkea todos los targets del workspace (p. ej. cargo check --workspace --all-targets --locked) con tiempo frío y caliente medidos y registrados en docs/testing/pyramid.md
- [x] #2 #2 Prueba discriminante registrada: reintroduciendo el E0063 de TASK-305 o el E0599 de TASK-309 el stage sale rojo
- [x] #3 #3 Los tests de integración de editor-application y editor-bevy se ejecutan en contracts, con el tiempo medido antes y después
- [ ] #4 #4 Cerrar una tarea exige recibo de quick+contracts válido para HEAD+árbol y deja la línea de evidencia en la tarea (herramienta sobre la CLI de Backlog.md, documentada en AGENTS.md); sin recibo el cierre falla con un mensaje que dice qué gate falta
<!-- AC:END -->
