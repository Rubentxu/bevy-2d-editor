---
id: TASK-123
title: 'runtime-preview-v2: dos tests de contrato condicional rojos deterministicos'
status: In Progress
assignee: []
created_date: '2026-12-15T18:37:55Z'
labels:
  - ux
  - gui
  - tests
dependencies: []
priority: medium
ordinal: 123000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado de TASK-112: tests rebuild cause section renders structurally (:156) y warnings section renders structurally (:174) de frontend/tests/runtime-preview-v2.spec.ts asertan visibles .rpi-rebuild-cause y .rpi-warnings, pero RuntimePreviewInspector.tsx:154,162 solo los renderiza con datos (rebuildCause no nulo, warnings.length > 0). Sin rebuild ni warnings en el setup, nunca aparecen (rojo determinista 2/2 corridas). Cableados en pipeline con grep-invert explicito y justificado. Fix correcto: conducir un rebuild real en Play y/o un warning real en el setup y asertar contenido, o redefinir el contrato del test como condicional con conteo (nunca asserts debiles silenciosos).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ambos tests en verde sin grep-invert, asertando el contrato condicional real con datos provocados en el setup
- [ ] #2 runtime-preview-v2.spec.ts sin exclusiones corre dentro de la cohorte en dos ejecuciones consecutivas
<!-- AC:END -->


## Estado (2026-12-15)

Worker asignado en worktree aislado (tests condicionales de runtime-preview-v2 con datos provocados en el setup).
