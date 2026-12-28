---
id: TASK-735
title: Separar campaña, ciclo de intento y presentación del Player
status: To Do
assignee: []
created_date: '2026-12-28T21:47:47Z'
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
- [ ] #1 Separar caso de campaña y presentación de wiring; conservar guardado, avance, resultado y salida.
- [ ] #2 Paridad Play/Player/headless del corpus y transición nivel a nivel automatizada; no declarar partida humana.
- [ ] #3 Evaluar scheduling paralelo solo como benchmark opcional después de retirar estado ambiental y con determinismo; no activarlo sin mejora.
<!-- AC:END -->
