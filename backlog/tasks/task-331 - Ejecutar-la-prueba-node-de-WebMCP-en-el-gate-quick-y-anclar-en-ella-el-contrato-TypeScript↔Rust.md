---
id: TASK-331
title: >-
  Ejecutar la prueba node de WebMCP en el gate quick y anclar en ella el
  contrato TypeScript↔Rust
status: Done
assignee: []
created_date: '2026-12-24T19:28:38Z'
updated_date: '2026-12-25T09:19:46Z'
labels:
  - audit-2026-12-r2
  - testing
  - frontend
  - area:frontend
  - clase:enhancement
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - frontend/src/services/webmcp-adapter.test.ts
priority: high
type: enhancement
ordinal: 331000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
frontend/src/services/webmcp-adapter.test.ts (1017 líneas) es una prueba sin navegador que cubre el adaptador WebMCP, el catálogo derivado y el dispatcher EditorGateway: 110 aserciones que pasan en 0,07 s (1,1 s compilando con tsc; medido en la auditoría). No la ejecuta ningún gate: package.json no tiene runner y su cabecera admite «no node test runner in this repo»; tests/webmcp-real-session.spec.ts:14 la llama «the regression suite». Es la protección más barata del repo y está muerta. frontend/src/hooks/useDockPrefs.migration.test.ts está en la misma situación. Además el protocolo TS↔Rust está copiado a mano (engine-bridge.ts, sdk/types.ts, sdk/errors.ts) sin ancla: tests/gateway-contract.spec.ts compara contra un mock escrito en el propio test.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 Un stage del gate quick compila y ejecuta la prueba node (<=3 s en caliente) y falla si falla una aserción; la prueba de migración de dock también corre
- [x] #2 #2 Un golden JSON generado por Rust (snapshot de escena, changeset pendiente y error) se compara desde TypeScript: cambiar la forma en Rust rompe el test
- [x] #3 #3 El inventario de tests cuenta ambas pruebas como cableadas (0 huérfanos)
<!-- AC:END -->
