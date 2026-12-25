---
id: TASK-121
title: Migrar pipelines de GitHub Actions a PipelineK local
status: Done
assignee: []
created_date: '2026-12-15T13:54:19Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: high
type: task
ordinal: 121000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Norma del operador (2026-12-15): no usar GitHub Actions; todos los pipelines con PipelineK y la skill pipelinek-local-ci. Hoy el repo depende de .github/workflows/ci.yml (cohorte Playwright de 52 pasos + jobs de gates estaticos, Rust, artefacto WASM), archcheck.yml y policy-guard.yml. Migrar la definicion completa a pipelines PipelineK locales ejecutables, con journal/control-root fuera del repo, reutilizando los comandos reales del repo (cargo, npm, npx playwright, bld segun aplique) sin inventar DSL ni targets. GitHub queda solo como almacen de codigo; ningun gate de integracion depende de checks de GitHub.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Existe pipeline PipelineK en el repo que compila (validate) y replica los gates actuales: estaticos de frontend, Rust workspace, artefacto WASM, ratchets de arquitectura/guardas y la cohorte Playwright completa con sus configs dedicadas
- [x] #2 Cada pipeline migrada acredita positivo real y negativo discriminante (un fallo introducido a proposito se ve rojo con RunFinished.outcome de fallo; exit, eventos y outcome consistentes)
- [x] #3 Performance diaria no bloqueante definida como pipeline separada con umbrales registrados de TASK-110; sin dependencia de servicios remotos obligatorios ni secretos en argv/logs
- [x] #4 Los workflows de .github/workflows se eliminan tras verificar la equivalencia local y las referencias en la documentacion del proyecto quedan actualizadas a PipelineK
<!-- AC:END -->

## Scope split (2026-12-15)

Norma del operador: sin GitHub Actions en adelante; no se empujan cambios a main ni se fusionan PRs mientras no exista gate PipelineK equivalente (una cohesion de GitHub quedo cancelada al adoptar la norma). Corte 1: descubrimiento de firmas DSL + inventario de jobs de ci.yml/archcheck/policy-guard clasificados segun la skill + scaffold de pipelines (full + gates + performance diaria) con validate limpio, positivo real y negativo discriminante sobre la pipeline de gates. Corte 2: ejecucion completa local de la cohorte y eliminacion de .github/workflows con equivalencia registrada.

## Cierre (2026-12-15)

- Pipelines en repo: `pipelines/ci/full.pipeline.kts`, `pipelines/gates/contracts.pipeline.kts`, `pipelines/maintenance/performance.pipeline.kts` (validate limpio).
- Corte 1: positivo real en contracts (`fbcfd17a-ae4b-4fcf-a4b1-4a64143d7eea`) y negativo discriminante (`c8a1cd91…`, failure esperado).
- Corte 2 (equivalencia): corrida completa local SUCCESS sobre `69b7141`, run `1620f164-2e3a-41ee-9c65-6014a2aa30fc` (FULL_EXIT=0): docs-check, pureza, arch-fitness, cargo-graph, globals, frontend-build, rust-workspace y cohorte Playwright completa (54 steps) en verde. Hallazgos de calibracion local registrados en commits: seccion CHANGELOG v0.110.11 ausente (docs-check), presupuesto WASM dev 25→27 MB (local 25.63 MB gzip rustc 1.99/wasm-pack 0.14 vs 16.83 MB en GH estable, mismo arbol #308), `playwright install --with-deps` retirado (sudo sin password en este host), timeout de readiness 30→60 s (task58 timeout solo bajo cohorte; pasa aislada).
- GitHub: workflows deshabilitados via API (`disabled_manually`: ci, archcheck, policy-guard) y eliminados del repo (`f128913`); dependabot.yml eliminado (`315e70c`); pila pusheada sin disparar runs. `docs/branch-protection.md` actualizado a la norma PipelineK.
- policy-guard: sin equivalente local — exigia numero de PR y token de forge; queda diferido y declarado, no duplicado en silencio. Su funcion efectiva era guardarrail de PRs en GitHub, que ya no es la superficie de integracion.
