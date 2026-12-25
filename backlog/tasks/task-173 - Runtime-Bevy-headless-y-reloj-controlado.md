---
id: TASK-173
title: Runtime Bevy headless y reloj controlado
status: Done
assignee: []
created_date: '2026-12-23T14:39:34Z'
updated_date: '2026-12-25T09:19:24Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-172
priority: high
type: task
ordinal: 173000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reutilizar sistemas de gameplay; separar presentación de simulación; entradas y ticks explícitos.
Anclajes: editor-bevy/src/preview_runtime.rs; logic_evaluator.rs; examples-bevy-harness.
Reconciliar antes de crear: TASK-147, TASK-149, TASK-159. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A03 de bevy2d-agent-first-backlog.zip (proposals/A03.md, intake.json). La clave A03 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar escena real sin navegador ni ventana; repetir entradas y comparar estados con tolerancias documentadas; no duplicar física.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
HeadlessRunner en examples-bevy-harness orquestando los plugins de gameplay existentes (MinimalPlugins + Input + PlayerMovement/Jump/EnemyPatrol/Pickup) sobre la escena real platformer-minimal, sin ventana ni navegador: reloj ManualDuration 0.1s (un App::update por tick, sin sleeps), entradas por tick via ButtonInput existente, warm-up sobre mundo vacio, snapshot Transform+patrulla y compare con tolerancias documentadas (replay 1e-4, analitico 0.5). AC1 demostrado: escenario NONE/RIGHT/RIGHT/RIGHT+JUMP/NONE con jugador en (60,40), enemigo patrullando y pickup despawnado en t0; replay determinista, independencia de presentacion y divergencia detectada. Evidencia reejecutada por el supervisor con bld: headless_runtime --ignored PASS 4/4. Commit eb8ceb4 en main local, sin push. Limites: determinismo acotado a este binario/sistemas; sin render (TASK-179), sin observabilidad (178), sin portar logica frontend (no hay fisica duplicada en TS para esta muestra).
<!-- SECTION:FINAL_SUMMARY:END -->
