---
id: TASK-394
title: Reducir complejidad residual del CLI por capacidad
status: In Progress
assignee: []
created_date: '2026-12-25T11:00:36Z'
updated_date: '2026-12-25T11:45:26Z'
labels:
  - deuda-tecnica
  - consolidacion-r4
  - area:editor
  - clase:task
  - oleada:consolidacion-tecnica
dependencies: []
priority: medium
type: task
ordinal: 394000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-279 ya separó dispatch; no repetir. scene_cli.rs conserva 4823 líneas; identificar handlers con lógica de negocio o cambio disperso.
Ámbito: crates/editor-application/src/scene_cli.rs
Referencias: TASK-279
Verificación: tests CLI focales y golden outputs
Sucesora residual de TASK-279 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Coordinar con la de errores semánticos de lectura: ambas tocan scene_cli.rs; no ejecutar concurrentemente sobre ese fichero.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Extraer únicamente responsabilidad mezclada demostrada, reutilizando servicios y dispatch.
- [ ] #2 Contrato JSON, argumentos y exit codes existentes preservados mediante corpus focal.
<!-- AC:END -->
