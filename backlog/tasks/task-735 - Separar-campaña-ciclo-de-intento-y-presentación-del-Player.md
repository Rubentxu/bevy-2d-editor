---
id: TASK-735
title: Separar campaña, ciclo de intento y presentación del Player
status: Done
assignee: []
created_date: '2026-12-28T21:47:47Z'
updated_date: '2026-12-28T23:05:12Z'
labels:
  - r26
  - r26-b34
  - player
dependencies:
  - TASK-730
  - TASK-713
priority: medium
ordinal: 735000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b34 · P1 · fuentes: R26-09
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Control de campaña, presentación y composición runtime se mezclan; extraer sin cambiar semántica de Player.

Propietario funcional: player. Alcance candidato: crates/editor-bevy/src/bin/play-window.rs, crates/editor-bevy/src/player_presentation.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-658, TASK-676, TASK-684.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L1004
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L1509
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L1767
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bin/play-window.rs#L2166

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests player/headless y nivel 3; Full requerido si cambia scheduler.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Separar caso de campaña y presentación de wiring; conservar guardado, avance, resultado y salida.
- [x] #2 Paridad Play/Player/headless del corpus y transición nivel a nivel automatizada; no declarar partida humana.
- [x] #3 Evaluar scheduling paralelo solo como benchmark opcional después de retirar estado ambiental y con determinismo; no activarlo sin mejora.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 6c51a23 (commit del worker 76332c0 en worktree aislado, vía índice temporal). Seams campaign/attempt/presentation en play-window con cuerpos verbatim; player_presentation.rs no requirió cambios. Evidencia: play-window bin 43 passed (x2), player_presentation 15 passed/1 ignored GPU, play_script 12 passed; smoke real campaña LUMI 8/8 con progreso persistido. NOT_RUN honestos: teclado real en ventana (no sustituye TASK-638) y benchmark paralelo (precondición de retirar estado ambiental no cumplida; scheduler sin cambios semánticos).
<!-- SECTION:FINAL_SUMMARY:END -->
