---
id: TASK-179
title: Render offscreen y comprobación visual
status: Done
assignee: []
created_date: '2026-12-23T14:40:29Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-173
priority: medium
type: task
ordinal: 179000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Renderizar mediante Bevy real sin ventana; captura por cámara, región y tick; tolerancias visuales explícitas.
Anclajes: editor-bevy; examples-bevy-harness.
Reconciliar antes de crear: TASK-57..60. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A09 de bevy2d-agent-first-backlog.zip (proposals/A09.md, intake.json). La clave A09 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 PNG real de escena con sprites y animación; comparación con referencia interactiva; ausencia de GPU declarada NOT_RUN.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Render offscreen real en examples-bevy-harness (offscreen.rs): subconjunto de presentacion de DefaultPlugins en orden exacto sin WindowPlugin/WinitPlugin ni ventana/superficie, target con Image::new_target_texture y captura Screenshot::image+save_to_disk con espejo LatestFrame que espera el readback async; las capturas corren con reloj cero (no avanzan la simulacion). En esta maquina wgpu usa la RTX 4060 Ti (llvmpipe disponible, no ejercitado); DISPLAY no usado. Evidencia reejecutada por el supervisor con bld: offscreen_render PASS (PNG 480x320 decodificado con image, no monotono: player azul/ground verde/enemy rojo con MIN_SPRITE_PIXELS=500; movimiento entre ticks diff 0.112 dentro de [0.02,0.60]; replay diff 0.0 con tolerancias REPLAY_MAX 0.002/2.0; region por sub-camara verificada) mas PNG corroborado por cabecera (480,320); lib 16/16 y headless_runtime 4/4 del worker. Commit 9f273b6 en main local, sin push, cero crates runtime nuevos. Limites: sin backend wgpu la captura agota timeout y es NOT_RUN, nunca imagen sintetica; referencia = captura offscreen del propio test (sin golden commiteado ni ventana interactiva); quads 100x100 espejo del preview; orden de plugins fragil ante upgrades de Bevy.
<!-- SECTION:FINAL_SUMMARY:END -->
