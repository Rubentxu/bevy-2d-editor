---
id: TASK-424
title: Diagnósticos tipados de extremo a extremo
status: In Progress
assignee: []
created_date: '2026-12-25T17:37:36Z'
updated_date: '2026-12-25T18:53:49Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:preview
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: medium
type: task
ordinal: 424000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Conversión Rust→Value→Rust y filter_map descartan errores. Caracterizar propietario y frecuencia; compartir tipos y serializar en frontera externa.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Runtime
Referencias: crates/editor-bevy/src/preview_runtime.rs, crates/editor-model/src/session_port.rs
Antecedentes: TASK-411, TASK-414
Verificación: Unitarias y contrato de snapshot
Sucesora residual de TASK-411, TASK-414 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Diagnósticos conservan causa, identidad y contrato JSON.
- [ ] #2 Eliminar conversiones redundantes justificadas sin dependencias inversas.
- [ ] #3 Medir coste y comprobar aislamiento y fallback visual.
<!-- AC:END -->
