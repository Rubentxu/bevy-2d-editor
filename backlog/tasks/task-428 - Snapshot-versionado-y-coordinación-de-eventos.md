---
id: TASK-428
title: Snapshot versionado y coordinación de eventos
status: In Progress
assignee: []
created_date: '2026-12-25T17:38:08Z'
updated_date: '2026-12-25T19:15:15Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:frontend
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 428000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
DT-R6-11/12: publicar documento y revisión de una misma observación; incluir dispatch y eventos existentes. No añadir bus. Caracterizar cambios concurrentes, cambio de escena y desmontaje.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Frontend Gateway + SceneFocus
Referencias: frontend/src/hooks/useSceneState.ts:105-127, frontend/src/hooks/useSceneState.ts:157-219, frontend/src/services/EditorGateway.ts:1151-1178
Antecedentes: TASK-340, TASK-405
Verificación: Node con adaptador controlado, contrato Rust/WASM y GUI focal
Sucesora residual de TASK-340, TASK-405 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Prueba determinista demuestra que no se publica snapshot asociado a otra revisión, incluso al agotar reintentos o recibir resultados fuera de orden.
- [ ] #2 Dispatch y notificación preservan contrato y eliminan dependencia de setTimeout(0) cuando sea viable; fallback explícito si revisión desconocida.
- [ ] #3 Medir llamadas WASM antes/después; conservar recuperación y recorrido GUI focal.
<!-- AC:END -->
