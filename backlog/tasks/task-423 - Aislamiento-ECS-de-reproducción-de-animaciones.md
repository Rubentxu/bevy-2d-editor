---
id: TASK-423
title: Aislamiento ECS de reproducción de animaciones
status: Done
assignee: []
created_date: '2026-12-25T17:37:29Z'
updated_date: '2026-12-25T18:53:49Z'
labels:
  - deuda-tecnica
  - consolidacion-r6
  - area:preview
  - clase:task
  - oleada:consolidacion-r6
dependencies: []
priority: high
type: task
ordinal: 423000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
ANIMATION_REQUESTS y ANIMATION_PLAYBACK_STATES permanecen thread-local. Migrar al propietario ECS existente y extraer subsistema de reproducción solo si mejora el seam.
Reconciliar por responsabilidad y AC con tablero/ramas activas; si equivalente ya verificado, omitir; si parcial, refinar por CLI sin reducir aceptación.
Reserva: Runtime
Referencias: crates/editor-bevy/src/preview_runtime.rs
Antecedentes: TASK-411, TASK-413, TASK-419
Verificación: Dos mundos Bevy y recorrido GUI
Sucesora residual de TASK-411, TASK-413, TASK-419 (Done; no reabre ni duplica: hoy solo queda la deuda residual descrita).
Sin milestone deliberado (m-10 está aparcado; el resto de hitos están completados).
Verificado al integrar: ANIMATION_REQUESTS y ANIMATION_PLAYBACK_STATES siguen thread_local en preview_runtime.rs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos mundos en el mismo hilo mantienen solicitudes y reproducción independientes.
- [x] #2 Preservar poster, pause, seek, markers, hot reload y contratos WASM.
- [x] #3 Sin segundo registro global ni bus propio; pruebas headless y smoke focal.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: two_worlds_same_thread ok sobre e5b931a y los thread_local de animacion solo quedan en comentario historico. AnimationPlayback es recurso ECS por mundo junto a SpriteDiagnostics; puente WASM stagea en session (sin bus ni registro global nuevo) y la sonda conserva el JSON. Sin extraccion de modulo: acoplamiento con binding/poster/sprites demostrado, seam no limpio (documentado). Smoke task59 verde; archcheck-globals roto preexistente ajeno declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
