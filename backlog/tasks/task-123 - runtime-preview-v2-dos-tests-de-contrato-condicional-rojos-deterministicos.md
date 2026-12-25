---
id: TASK-123
title: 'runtime-preview-v2: dos tests de contrato condicional rojos deterministicos'
status: Done
assignee: []
created_date: '2026-12-15T18:37:55Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 123000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivado de TASK-112: tests rebuild cause section renders structurally (:156) y warnings section renders structurally (:174) de frontend/tests/runtime-preview-v2.spec.ts asertan visibles .rpi-rebuild-cause y .rpi-warnings, pero RuntimePreviewInspector.tsx:154,162 solo los renderiza con datos (rebuildCause no nulo, warnings.length > 0). Sin rebuild ni warnings en el setup, nunca aparecen (rojo determinista 2/2 corridas). Cableados en pipeline con grep-invert explicito y justificado. Fix correcto: conducir un rebuild real en Play y/o un warning real en el setup y asertar contenido, o redefinir el contrato del test como condicional con conteo (nunca asserts debiles silenciosos).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ambos tests en verde sin grep-invert, asertando el contrato condicional real con datos provocados en el setup
- [x] #2 runtime-preview-v2.spec.ts sin exclusiones corre dentro de la cohorte en dos ejecuciones consecutivas
<!-- AC:END -->

## Cierre (2026-12-15)

Contrato condicional de ambas secciones (conteo en las dos ramas) adoptado primero con inyeccion por seam divulgada; superseded en la misma integracion por TASK-124, que sustituyo los Branch B por disparadores reales (rebuild al cargar en Edit + Play; sprite con asset nunca importado para warnings) sin sobrescribir ningun window.*_wasm.

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
