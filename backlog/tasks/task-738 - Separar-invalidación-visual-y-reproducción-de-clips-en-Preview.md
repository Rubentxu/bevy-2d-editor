---
id: TASK-738
title: Separar invalidación visual y reproducción de clips en Preview
status: Done
assignee: []
created_date: '2026-12-28T21:48:21Z'
updated_date: '2026-12-28T23:37:29Z'
labels:
  - r26
  - r26-b26
  - preview
dependencies:
  - TASK-730
  - TASK-734
priority: medium
ordinal: 738000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b26 · P1 · fuentes: R26-07, PILOTO-SRP
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Se han extraído diagnósticos/texturas/intento; queda animación e invalidación visual mezclada.

Propietario funcional: preview. Alcance candidato: crates/editor-bevy/src/preview_runtime.rs, crates/editor-bevy/src/preview_*.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-656, TASK-657, TASK-658.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L803
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L1346

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests animación y preview; browser Play focal cuando aplique.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Aislar reproducción, poster/seek y actualización visual por propietario; reusar preview_diagnostics y preview_texture_resolution.
- [x] #2 Mantener schedule/order, reexports, clip con marker y frame visible; sin duplicar componente gameplay.
- [x] #3 Caracterizar cambios de clip y rebuild antes/después, comparar diagnóstico.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 059ac08 (candidato 0525ef9 de worktree aislado vía índice temporal; merge-tree limpio). Nuevo submódulo preview_animation.rs con owners separados: reproducción (AnimationPlayback/AnimRequest, apply_entity_intents, rebind_stale_state), poster/seek (binding de spawn, gate TASK-169, seek como intent) y actualización visual (apply_no_state_visual, apply_playback_frame); advance_animation_clips compone en el mismo orden, sin tocar líneas de schedule. Evidencia: preview_runtime 78 passed baseline y tras movimiento literal, 82 con 4 tests de caracterización nuevos; lib editor-bevy 619 passed/1 ignored; cargo check wasm32 Finished. NOT_RUN honesto: Play en navegador focal (solo compilación wasm32).
<!-- SECTION:FINAL_SUMMARY:END -->
