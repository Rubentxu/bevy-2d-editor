---
id: TASK-429
title: Telemetría incremental de lógica
status: In Progress
assignee: []
created_date: '2026-12-25T17:38:16Z'
updated_date: '2026-12-25T19:24:20Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:frontend
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: medium
type: task
ordinal: 429000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-R6-13: reutilizar anillo de activación y cursor o revisión existentes; evitar solapamiento y serialización repetida. Mantener polling >=1s mientras no exista evento fiable.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Frontend telemetría + runtime
Referencias: frontend/src/hooks/useLogicActivation.ts:73-148
Antecedentes: TASK-340, TASK-406
Verificación: Node, Rust puro y testigo inspector
Sucesora residual de TASK-340, TASK-406 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un refresco activo por consumidor; respuestas antiguas no sobrescriben nuevas ni sobreviven al desmontaje.
- [ ] #2 Distinguir vacío, fallo y obsolescencia; conservar estado útil y causa.
- [ ] #3 Medir consultas, bytes y renders en escenario representativo; adoptar cambios de transporte solo con beneficio y paridad.
<!-- AC:END -->
