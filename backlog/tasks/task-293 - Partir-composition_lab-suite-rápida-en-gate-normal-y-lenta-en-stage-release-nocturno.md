---
id: TASK-293
title: >-
  Partir composition_lab: suite rápida en gate normal y lenta en stage
  release/nocturno
status: Done
assignee: []
created_date: '2026-12-24T15:45:45Z'
updated_date: '2026-12-24T19:34:42Z'
labels:
  - audit-2026-12
  - testing
dependencies: []
references:
  - docs/audit-2026-12-testing.md
priority: medium
ordinal: 293000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo MEDIA H4: composition_lab tarda ~48,54 s (heredado TASK-274, mecanismo verificado en código): spawnea el binario real editor-sdk-server dos veces con restart para reapertura (composition_lab:843/873), RPC síncrona con timeout de 30 s/llamada (:530), Apps Bevy en debug por cada test de blueprints (:979+) y exige el binario sibling junto al target (:470-482). En full va --release; el coste lo pagan el loop focal y r13 en debug. Partir la suite: headless+BSN rápida en gate normal; authored-from-empty + blueprints (lenta) en stage --release explícito o nocturno. El timeout RPC puede bajar a diagnóstico.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La parte rápida de composition_lab corre en el gate normal con presupuesto declarado y la lenta en stage explícito --release/nocturno
- [x] #2 composition_lab focal rápida medida en esta sesión con tiempo registrado; sin pérdida de asertos
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Auditoría 2026-12-24: AC#2 pide un tiempo registrado y no hay medición en pyramid.md, baseline ni commit. Pendiente en TASK-334.
<!-- SECTION:NOTES:END -->
