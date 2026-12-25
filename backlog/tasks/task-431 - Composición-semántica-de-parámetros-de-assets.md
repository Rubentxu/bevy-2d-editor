---
id: TASK-431
title: Composición semántica de parámetros de assets
status: In Progress
assignee: []
created_date: '2026-12-25T17:38:32Z'
updated_date: '2026-12-25T19:30:54Z'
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
- [ ] #1 Composición determinista con precedencia documentada y casos de ausencia, objeto y formatos legacy.
- [ ] #2 Parámetros efectivos y provenance coinciden; contratos de proveedores existentes preservados.
- [ ] #3 Pruebas puras de composición y compatibilidad; reutilizar validación existente sin nuevo registro.
<!-- AC:END -->
