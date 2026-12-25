---
id: TASK-386
title: Reparar la etapa frontend-node-tests del quick rota por TASK-329
status: In Progress
assignee: []
created_date: '2026-12-25T03:17:52Z'
updated_date: '2026-12-25T03:18:12Z'
labels:
  - testing
dependencies: []
priority: high
ordinal: 386000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-334 midio el quick y lo encontro rojo antes de llegar a Rust: el stage frontend-node-tests (TASK-331) compila con tsc --module commonjs y falla TS1343/TS2339 porque EditorGateway importa engine-bridge, cuyo import.meta.env (gate DEV de window.__editorTest__ introducido por TASK-329) es ilegal en salida CommonJS. Es una regresion de 329 que 331 no podia ver (331 cableo el stage antes de que 329 cambiara el grafo de imports). Hay que dejar el stage compilando y ejecutando las pruebas node (webmcp-adapter + useDockPrefs.migration, 118 aserciones) sin romper el gate DEV de __editorTest__ en Vite ni la superficie de produccion de 329: opciones a valorar con evidencia (compilar el stage con bundler que resuelva import.meta.env, o hacer el chequeo DEV compilable en CJS sin perder el gate). Exito: gate quick completo en verde en caliente dentro del tope nuevo de 30 s de budget.mjs, con la prueba negativa de que una asercion rota sigue tumbando el stage.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 quick completo en verde (frontend-node-tests incluido) en caliente
- [ ] #2 window.__editorTest__ sigue gateado a DEV y la sonda de produccion de TASK-329 sigue intacta
<!-- AC:END -->
