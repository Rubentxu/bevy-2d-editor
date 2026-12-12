---
id: TASK-54
title: Reducir compilaciones WASM y tests repetidos en CI sin perder cobertura
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:26Z'
updated_date: '2026-12-12T23:33:14Z'
labels: []
dependencies: []
references:
  - .github/workflows/ci.yml#playwright-smoke
ordinal: 54000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
PRs siguen detectando regresiones críticas pero consumen menos tiempo y runners.

## Evidencia real requerida
Comparación de duraciones GitHub Actions en PR real antes/después; evidencia de detección de fallo inyectado en un test crítico.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- .github/workflows/ci.yml#playwright-smoke

Clave de migración: A06 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Medir duración real por job; wasm-pack y cohortes en 3 runs representativas; incluir coste del job más lento.
- [ ] #2 Reutilizar un WASM artifact identificado por commit cuando mejore tiempo; evitando recompilaciones redundantes y doble ejecución de E2E.
- [ ] #3 Mantener Rust unitarios por paquete; smoke y rutas críticas de persistencia/cambios; @full para main/release bajo presupuesto verificado.
<!-- AC:END -->
