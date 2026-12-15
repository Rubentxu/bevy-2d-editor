---
id: TASK-121
title: Migrar pipelines de GitHub Actions a PipelineK local
status: In Progress
assignee: []
created_date: '2026-12-15T13:54:19Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: high
ordinal: 121000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Norma del operador (2026-12-15): no usar GitHub Actions; todos los pipelines con PipelineK y la skill pipelinek-local-ci. Hoy el repo depende de .github/workflows/ci.yml (cohorte Playwright de 52 pasos + jobs de gates estaticos, Rust, artefacto WASM), archcheck.yml y policy-guard.yml. Migrar la definicion completa a pipelines PipelineK locales ejecutables, con journal/control-root fuera del repo, reutilizando los comandos reales del repo (cargo, npm, npx playwright, bld segun aplique) sin inventar DSL ni targets. GitHub queda solo como almacen de codigo; ningun gate de integracion depende de checks de GitHub.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Existe pipeline PipelineK en el repo que compila (validate) y replica los gates actuales: estaticos de frontend, Rust workspace, artefacto WASM, ratchets de arquitectura/guardas y la cohorte Playwright completa con sus configs dedicadas
- [ ] #2 Cada pipeline migrada acredita positivo real y negativo discriminante (un fallo introducido a proposito se ve rojo con RunFinished.outcome de fallo; exit, eventos y outcome consistentes)
- [ ] #3 Performance diaria no bloqueante definida como pipeline separada con umbrales registrados de TASK-110; sin dependencia de servicios remotos obligatorios ni secretos en argv/logs
- [ ] #4 Los workflows de .github/workflows se eliminan tras verificar la equivalencia local y las referencias en la documentacion del proyecto quedan actualizadas a PipelineK
<!-- AC:END -->

## Scope split (2026-12-15)

Norma del operador: sin GitHub Actions en adelante; no se empujan cambios a main ni se fusionan PRs mientras no exista gate PipelineK equivalente (una cohesion de GitHub quedo cancelada al adoptar la norma). Corte 1: descubrimiento de firmas DSL + inventario de jobs de ci.yml/archcheck/policy-guard clasificados segun la skill + scaffold de pipelines (full + gates + performance diaria) con validate limpio, positivo real y negativo discriminante sobre la pipeline de gates. Corte 2: ejecucion completa local de la cohorte y eliminacion de .github/workflows con equivalencia registrada.
