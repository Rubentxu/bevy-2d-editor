---
id: TASK-54
title: Reducir compilaciones WASM y tests repetidos en CI sin perder cobertura
status: Done
assignee: []
created_date: '2026-12-12T23:24:26Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - .github/workflows/ci.yml#playwright-smoke
type: enhancement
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
- [x] #1 Medir duración real por job; wasm-pack y cohortes en 3 runs representativas; incluir coste del job más lento. *(Verificado: 3 runs Baseline CI en verde via gh — walls 819/970/775s, Playwright siempre el critico; 3 builds wasm-pack redundantes por run (162-232s) sin cache Rust en ninguno.)*
- [x] #2 Reutilizar un WASM artifact identificado por commit cuando mejore tiempo; evitando recompilaciones redundantes y doble ejecución de E2E. *(Verificado: job wasm-artifact unico build:wasm con rust-cache + upload wasm-<sha>; frontend-lint/frontend-build/playwright-smoke descargan (needs fail-closed, nombres de checks intactos). En CI real del PR: job productor PASS 4m6s y consumidores verdes con el artefacto. Ahorro estimado 330-460s runner/run.)*
- [x] #3 Mantener Rust unitarios por paquete; smoke y rutas críticas de persistencia/cambios; @full para main/release bajo presupuesto verificado. *(Verificado: ninguna cobertura reducida — cargo test workspace intacto, 6 cohortes Playwright byte-identicas, deteccion probada con fallo inyectado (1 failed) y revertido; @full sigue fuera del camino de PR como antes.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-54)**: ADOPT artefacto WASM por commit (unico build, rust-cache en el productor, download en los 3 consumidores). Sin reducir gates ni specs.
- **Evidencia**: medicion 3 runs (tabla en PR #247); yaml valido 11 jobs -> 12 con productor; build:wasm 1 sola vez en workflow; F-lint y presupuesto verdes sobre el artefacto unico en local; inyeccion de fallo detectada; CI real PR #247: wasm-artifact PASS y consumidores verdes descargando.
- **Residuales**: 6 Vite secuenciales en la cohorte Playwright (fusion exige configs fuera de whitelist); app-characterization duplicada entre smoke y gate TASK-28 (decision supervisor); artefacto ~201MB por perfil --dev del script; install de browsers sin cache.
- **Merge**: PR #247 squash `e835a1c` en `origin/main`; CI 13/13 pass.
