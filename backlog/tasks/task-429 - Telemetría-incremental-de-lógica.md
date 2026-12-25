---
id: TASK-429
title: Telemetría incremental de lógica
status: Done
assignee: []
created_date: '2026-12-25T17:38:16Z'
updated_date: '2026-12-25T19:30:22Z'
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
- [x] #1 Un refresco activo por consumidor; respuestas antiguas no sobrescriben nuevas ni sobreviven al desmontaje.
- [x] #2 Distinguir vacío, fallo y obsolescencia; conservar estado útil y causa.
- [x] #3 Medir consultas, bytes y renders en escenario representativo; adoptar cambios de transporte solo con beneficio y paridad.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 errores y proofs quick PASS (136+33+71) sobre 2d46dc7/bd8b510. Telemetria incremental con un refresco activo por consumidor (sin solapes), respuestas viejas descartadas y sin supervivencia al desmontaje (guardas por consumidor); vacio/fallo/obsolescencia distinguidos conservando estado util; polling >=1s mantenido. Medicion y escenario en el reporte del worker (proof task429 commiteado).
<!-- SECTION:FINAL_SUMMARY:END -->
