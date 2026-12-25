---
id: TASK-431
title: Composición semántica de parámetros de assets
status: Done
assignee: []
created_date: '2026-12-25T17:38:32Z'
updated_date: '2026-12-25T19:36:18Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:assets
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: medium
type: task
ordinal: 431000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-R6-15: caracterizar perfiles legacy y reglas de overlay; distinguir ArtProfile, Provider, EffectiveParameters y Provenance. Evitar convenciones implícitas sin romper consumidores.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Asset Factory
Referencias: crates/editor-application/src/extension/asset_factory.rs:1043-1089
Antecedentes: TASK-406
Verificación: Rust puro y proveedor fake existente
Sucesora residual de TASK-406 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Composición determinista con precedencia documentada y casos de ausencia, objeto y formatos legacy.
- [x] #2 Parámetros efectivos y provenance coinciden; contratos de proveedores existentes preservados.
- [x] #3 Pruebas puras de composición y compatibilidad; reutilizar validación existente sin nuevo registro.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: asset_factory 24/24 sobre a933602. compose_parameters pura y total con precedencia documentada (ausencia=null={} por capa; legacy no-objeto envuelto; gana caller por clave incluso null explicito; colisiones sinteticas al caller) e invariante parameters-objeto con sources por clave ganadora. Un unico EffectiveParameters alimenta al provider y a ProvenanceRecord (+parameter_sources aditivo con default); fallback recompone y registra lo mismo. Unico cambio legacy: perfil null ya no emite profile_params:null. Provider HTTP real NOT_RUN como antes, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
