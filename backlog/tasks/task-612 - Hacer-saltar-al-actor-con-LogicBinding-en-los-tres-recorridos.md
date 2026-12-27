---
id: TASK-612
title: Hacer saltar al actor con LogicBinding en los tres recorridos
status: Done
assignee: []
created_date: '2026-12-27T20:15:37Z'
updated_date: '2026-12-27T22:12:07Z'
labels: []
dependencies:
  - TASK-593
  - TASK-611
  - TASK-600
  - TASK-596
priority: high
ordinal: 612000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-02 · Compartir la evaluación de lga_recipe_jump sin introducir dependencia circular. El controlador produce intenciones y un único integrador actualiza la posición.
logic_evaluator, play-window, preview_runtime y adaptador del harness
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-555, TASK-576, TASK-578, TASK-579
logic-window.log y play-window.rs 3029–3110. La caracterización original usa secuencias distintas.
Fuente: Bevy-2D-R22-Rust.zip (BR-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una cinta idéntica con reposo, Space, ArrowUp y dirección mueve y aterriza al actor sin PlayerController en los tres recorridos.
- [ ] #2 Una entidad con controlador y lógica exige dueño explícito. No duplicar impulso ni desplazamiento.
- [ ] #3 Conservar el caso rojo histórico y comprobar recarga desde cero sin estado residual.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El actor con LogicBinding salta en los tres recorridos sin dependencia circular: evaluador y consumidor compartido viven en editor-bevy::logic_evaluator (depende de gameplay-runtime, nunca al revés; gameplay-runtime intacto); el controlador solo produce intenciones y un único integrador (platform_profile_system) mueve al actor. Rojo reproducido antes: preview con perfil+lógica subía 291 (doble integrador), ambiguo PlayerController+lógica saltaba 144 sin dueño, harness inerte. Verde: cinta idéntica (reposo/Space/ArrowUp/dirección/aterrizaje) en preview, Player y harness con la misma guarda de dueño (ambiguo → intenciones suprimidas + diagnóstico; dueño explícito rehabilita exactamente una ruta); trazas idénticas tras restore_match_state y rebuild fresco; caso rojo histórico TASK-555 conservado intacto. Verificado supervisor: binario play-window 32/32. Commit dd74e01 (incluye toque mínimo declarado en actuator_bus.rs). NOT_RUN: Play WASM en navegador real y ventana nativa con display; cinta propia del caso ambiguo en preview/harness (mecanismo compartido + evidencia directa en Player); gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
