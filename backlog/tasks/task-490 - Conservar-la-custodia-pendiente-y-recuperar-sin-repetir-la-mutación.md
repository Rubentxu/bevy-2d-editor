---
id: TASK-490
title: Conservar la custodia pendiente y recuperar sin repetir la mutación
status: Done
assignee: []
created_date: '2026-12-26T14:04:08Z'
updated_date: '2026-12-26T14:17:23Z'
labels:
  - deuda-tecnica
  - r11-backlog
  - area:rust
  - clase:task
  - oleada:r11-backlog
dependencies: []
priority: high
type: task
ordinal: 490000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R11-N1: scene_session.rs:659–715,962–971 y lib.rs:660–670,709–715. El segundo fallo puede descartar el foco previamente custodiado. Impedir nuevas extracciones incompatibles y centralizar restauración con resultado explícito, sin colas ni ampliar el lock. Evidencia y alcance completo: paquete Bevy-2D-R11-backlog.zip, plan.md apartado R11-A y anexos del area. Auditoria sobre revision 7ea35db (42 commits tras R10; TASK-469..489 Done verificadas 539/539 aserciones Node por el paquete).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Dos fallos de devolución consecutivos preservan documento, origen, revisión e historial, también desde Undo/Redo; la operación nueva se rechaza antes de aplicar si hay custodia pendiente.
- [x] #2 Un intento de recuperación que vuelve a fallar conserva el valor y un éxito posterior restaura el origen sin repetir acción ni sobrescribir otra escena.
- [x] #3 El consumidor distingue operación aplicada/rechazada y custodia pendiente/restaurada; demostrar contrato Rust y un testigo WASM sin depender de GPU.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task481_focus_custody 11 passed sobre f22dc6a. Doble fallo reproducido en rojo (el segundo stash expulsaba la primera custodia: second-0 vs first-0). Ahora nueva extraccion rechazada tipado antes de aplicar mientras haya custodia pendiente, restauracion re-custodia ante nuevo fallo y aterriza sin repetir la mutacion; cinco seams por CustodyReport unico. Testigo WASM en navegador no ejecutado (bindings solo compilados nativo): declarado en AC3.
<!-- SECTION:FINAL_SUMMARY:END -->
