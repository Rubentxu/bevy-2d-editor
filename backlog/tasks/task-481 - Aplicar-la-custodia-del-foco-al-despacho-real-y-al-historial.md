---
id: TASK-481
title: Aplicar la custodia del foco al despacho real y al historial
status: In Progress
assignee: []
created_date: '2026-12-26T10:01:41Z'
updated_date: '2026-12-26T11:11:03Z'
labels:
  - deuda-tecnica
  - r10-backlog
  - area:rust
  - clase:task
  - oleada:r10-backlog
dependencies: []
priority: high
type: task
ordinal: 481000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R10-A · TASK-461, 439. lib.rs:458–466,560–645,1107–1120 y scene_session.rs:322–380. Reusar custodia existente y preservar propietario e identidad. Riesgo por inspección. Evidencia y alcance completo: paquete Bevy-2D-R10-backlog.zip, plan.md apartado R10-A y anexos. Oleada consolidada R9+R10: las 12 de R9 ya estan en el tablero como TASK-469..480.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Forzar fallo de devolución usando dispatch_command_via_kernel, Undo y Redo reales, con éxito y rechazo. No perder escena ni historial ni emitir éxito sin confirmar
- [ ] #2 Forzar cambio de foco o sesión entre extracción y devolución, conservar ambas escenas y sus historiales o rechazar el cambio mediante contrato explícito. Recuperar sin repetir mutación
- [ ] #3 Usar una frontera compartida, sin bloqueo durante el procesador ni bucle de carreras. Probar nativo y una trayectoria de consumidor WASM; documentar comportamiento bajo contención
<!-- AC:END -->
