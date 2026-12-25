---
id: TASK-394
title: Reducir complejidad residual del CLI por capacidad
status: Done
assignee: []
created_date: '2026-12-25T11:00:36Z'
updated_date: '2026-12-25T11:54:09Z'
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
- [x] #1 Extraer únicamente responsabilidad mezclada demostrada, reutilizando servicios y dispatch.
- [x] #2 Contrato JSON, argumentos y exit codes existentes preservados mediante corpus focal.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_cli 7/7 y atlas_cli_pack 5/5 sobre 3a75823. Extraido: decodificadores atlas ×3/x2 a atlas_cli.rs, seleccion SpriteBatch a sprite_cli.rs, lock de registro unico (handler 573->337 lineas; fichero 4828->4547). Caracterizacion previa al movimiento con mensajes verbatim; lo no extraido declarado con causa (enum CliError ya single-home TASK-279).
<!-- SECTION:FINAL_SUMMARY:END -->
