---
id: TASK-44
title: Sustituir polling de catálogos por revision events cuando aporte valor
status: Done
assignee: []
created_date: '2026-11-11T20:13:00Z'
updated_date: '2026-12-25T09:18:56Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-3
dependencies:
  - TASK-18
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H3.06
type: task
ordinal: 44000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
React deja de consultar cada 2s sin cambios de proyecto.

## Evidencia real requerida
Playwright create/rename/delete logic graph; medir número de llamadas; test dos eventos rápidos.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/App.tsx#refreshLogicGraphEntries

Clave de migración: H3.06 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Medir número de llamadas y latencia de actualización con y sin revision events. *(Verificado: misma spec sonda Playwright — idle 10s: 5 llamadas polling (huecos ~2s) -> 0 llamadas y 0 lecturas de revision; create->fila 1494ms acotado por tick -> inmediato por evento.)*
- [x] #2 Si se adopta; invalidar solo el catálogo afectado y manejar reconexión/reload. *(Verificado ADOPT solo catalogo logic graphs: revision u64 en editor-model + binding escalar; evento logic-graph-catalog-changed; focus/visibility compara revision y re-lista solo si cambio; init siempre fetch.)*
- [x] #3 La UI no pierde actualizaciones ante dos mutaciones rápidas o init. *(Verificado: dos creates bridge rapidos -> revision +2 y ambas filas tras focus, sin update perdido, 2 corridas; bracket revision->list->revision con re-list y single-flight.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-44)**: ADOPT para el catalogo de logic graphs. No existia mecanismo previo (la revision de editor-model es del historial de transacciones; el bus hot-reload no cubria catalogos).
- **Evidencia**: spec task44-revision-events 4/4 x2 + config dedicada en CI; Rust logic_catalog 4 nuevos + logic_state 17 + logic_session_cycle 6; vecinos de catalogo 12/12; tsc/eslint/prettier verdes.
- **Residuales**: rename/delete de logic graphs no existen en producto (unregister cubierto por tests Rust); grafos de usuario no sobreviven reload en catalogo en memoria (preexistente); multi-pestana no cubierto; otros catalogos siguen con polling.
- **Merge**: PR #244 squash `f90180b` en `origin/main`; CI 12/12 pass (incl. gate TASK-44 dedicado).
