---
id: TASK-415
title: Inicialización explícita de esquemas incorporados
status: Done
assignee: []
created_date: '2026-12-25T14:53:45Z'
updated_date: '2026-12-25T15:19:47Z'
labels:
  - deuda-tecnica
  - consolidacion-r5
  - area:store
  - clase:task
  - oleada:deuda-r5
dependencies: []
priority: medium
type: task
ordinal: 415000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Eliminar fallback silencioso de with_builtins cuando esquemas sean obligatorios; conservar error canónico.
Reserva: STORE
Referencias: crates/editor-application/src/scene_service.rs
Antecedentes: TASK-336, TASK-337
Verificación: Tests de inicialización y contrato
Sucesora residual de TASK-336, TASK-337 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Fallo de inicialización no se presenta como servicio sano.
- [x] #2 Arranque normal y contratos CLI/MCP/SDK preservados.
- [x] #3 Prueba negativa focal sin Bevy cuando viable.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: scene_service 3/3 + cohorte sin Bevy 2/2 sobre 7210ac9, sin unwrap_or_default residual. Antes un fallo/vacio de builtins dejaba servicio sano degradado en silencio; ahora new() es Result (service_unavailable canonico, sin codigos nuevos) y with_builtin_schemas explicito para composition roots. Err real del registro no forzable hoy (semillas deterministas): mapeo cubierto por unit test, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
