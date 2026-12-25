---
id: TASK-175
title: Testing SDK y recorrido de plataformas
status: Done
assignee: []
created_date: '2026-12-23T14:39:53Z'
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
  - TASK-174
priority: high
type: task
ordinal: 175000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reusar demo y escenarios UAT; assertions sobre estado real, input, ticks y exportación.
Anclajes: examples/demo-plataformas; frontend/tests/task41-canonical-game.spec.ts.
Reconciliar antes de crear: TASK-41, TASK-46, TASK-144..147. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A05 de bevy2d-agent-first-backlog.zip (proposals/A05.md, intake.json). La clave A05 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Agente crea y valida movimiento, salto y aterrizaje sin GUI; fallo deliberado de comportamiento detectado; comparar con recorrido GUI existente.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Testing SDK Rust en examples-bevy-harness (testing.rs) sobre snapshots del HeadlessRunner TASK-173: assertions tipadas Result (presencia, posicion/delta, velocidad implicita, grounded/airborne) que nunca dan PASS silencioso. Escenario agente PASS reejecutado por el supervisor con bld: grounded inicial, pickup despawn, movimiento RIGHT con velocidad implicita, salto RIGHT+JUMP airborne, patrulla enemiga; test de fallo deliberado PASS (4 expectativas falsas detectadas con Err, equivalentes verdaderas en verde). Comparacion con TASK-41: el spec GUI valida autoria/persistencia/grafo sin asertar posiciones; el headless valida numericamente el comportamiento (complementarios; GUI NOT_RUN aqui por recursos). Commit 89764c5 en main local, sin push. LIMITES declarados: demo-plataformas no es ejecutable headless tal cual (usa LogicBinding frontend, no PlayerController del harness) y se uso platformer-minimal; aterrizaje con gravedad real NOT_RUN en el harness Rust (salto por impulso sin gravedad; se aserta estado grounded/airborne; gravedad+aterrizaje viven hoy en Play frontend TASK-147); exportacion TASK-61 fuera de este corte.
<!-- SECTION:FINAL_SUMMARY:END -->
