---
id: TASK-636
title: Evitar rebotes desplazados y cruces rápidos invisibles
status: Done
assignee: []
created_date: '2026-12-27T20:19:35Z'
updated_date: '2026-12-28T00:36:14Z'
labels: []
dependencies:
  - TASK-633
priority: high
ordinal: 636000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SIM-08 · Corregir exceso de recorrido en la nueva versión y aplicar barrido relativo donde el caso lo exija.
enemy_patrol, collision, sensores y match_state
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-578, TASK-203
R18 niveles 3 y 5 más caso sintético de alta velocidad.
Fuente: Bevy-2D-R22-Rust.zip (SIM-08), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 La patrulla de rango 100 permanece en límites y conserva distancia al girar.
- [ ] #2 Una trayectoria que cruza por completo enemigo, moneda o puerta entre pasos tiene resultado definido. Una trayectoria cercana sin cruce no activa nada.
- [ ] #3 Medir coste y conservar replays históricos y orden de desenlaces.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Patrulla sin exceso y cruces rápidos con resultado definido: barrido relativo compartido (segment_crosses_box O(1) en collision.rs) consumido por moneda, enemigo/puerta/hazard (swept_contact en match_state) y sensores (sustituye la unión de AABBs de TASK-613); la patrulla refleja el resto dentro del mismo tick fuera de la versión histórica (multi-rebote, paso cero no-op) conservando la secuencia reflect-then-move de 10Hz verbatim. Rojo reproducido: patrulla a 100.33 fuera de límites, cruces en Playing y moneda sin recoger. Verde: rango 100 a 60Hz en límites 600 ticks con folding analítico exacto (giro tick 86), guarda histórica intacta (tick15=105, tick16=98); cruces completos de enemigo/moneda/puerta con resultado y casi-cruces sin activar (1px fuera, paralela 40px, diagonal de esquina); orden de desenlaces conservado con llegadas barridas; coste ~94ns/test de segmento (200k=18.94ms debug). Verificado supervisor: gameplay-runtime lib 73/73. Commit f7e88c0. NOT_RUN: sin fixture R18 con ese nombre en el repo (niveles 3/5 cubiertos por la batería de campaña de 8 niveles); lib completo de editor-bevy y gates PipelineK quedan para la integración. El barrido solo se activa fuera de la versión histórica: replays de 10Hz reproducen idénticos.
<!-- SECTION:FINAL_SUMMARY:END -->
