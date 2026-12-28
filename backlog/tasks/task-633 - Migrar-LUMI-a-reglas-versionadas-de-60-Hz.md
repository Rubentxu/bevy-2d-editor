---
id: TASK-633
title: Migrar LUMI a reglas versionadas de 60 Hz
status: Done
assignee: []
created_date: '2026-12-27T20:19:05Z'
updated_date: '2026-12-28T00:04:52Z'
labels: []
dependencies:
  - TASK-611
  - TASK-610
priority: high
ordinal: 633000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SIM-06 · Conservar los perfiles históricos y declarar la versión efectiva en proyecto, replay y paquete.
ReplayHeader, Gameplay Lab, proyecto, plantilla y campaña
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-578, TASK-583, TASK-584
R19 y corpus antiguo Forest Adventure.
Fuente: Bevy-2D-R22-Rust.zip (SIM-06), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un token de 100 ms equivale a seis pasos con un único flanco. Las rutas alternativas ganan y las originales 3 y 5 detectan impacto.
- [ ] #2 Un proyectil y temporizadores conservan duración física. Una versión desconocida detiene la carga con diagnóstico.
- [ ] #3 Comprobar el mismo resultado durante pausa, cambio de nivel y reinicio.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
LUMI migrado a reglas versionadas de 60 Hz con perfiles históricos conservados: SimulationRulesVersion (sim-rules-v1-10hz/v2-60hz) declarada en proyecto, campaña, escenas regeneradas y ReplayHeader (cruzada con tick_dt_nanos ±1ms), y viajando en data/ del paquete. RED: con v2, las originales de nivel-3/5 pierden por impacto (lose_enemy ticks 53/22); alternativas ganadoras fijadas en tests (nivel-3: 2 esperas + salto retrasado un token; nivel-5: RJ en token 20). Un token de 100ms = 6 pasos con único flanco (consume/expand_token); proyectil y temporizadores conservan duración física (RED 1.1s vs 0.183s → convertidos a ticks del perfil); versión desconocida detiene la carga (exit 3, diagnóstico, en replay/catálogo/bins) y contradicción versión/tick_dt rechazada. Mismo resultado en pausa, cambio de nivel y reinicio; validador 590: 8/8 en sdk/replay/paquete (PARTIAL solo por window_interaction NOT_RUN). Verificado supervisor: sim_rules_633 17/17. Commit 31ce3fc. NOT_RUN/condiciones: interacción real de ventana; consumo de la versión en preview Play del editor; estampado en BUILD-INFO.json (game_build.rs fuera de reserva); conversión de immunity_ticks de salud; gates PipelineK. resultados-590.json regenerado sobre binarios del árbol compartido: revisar/regenerar tras merge.
<!-- SECTION:FINAL_SUMMARY:END -->
