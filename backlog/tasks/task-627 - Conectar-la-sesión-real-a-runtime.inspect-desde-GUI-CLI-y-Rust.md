---
id: TASK-627
title: Conectar la sesión real a runtime.inspect desde GUI, CLI y Rust
status: Done
assignee: []
created_date: '2026-12-27T20:17:59Z'
updated_date: '2026-12-27T22:46:44Z'
labels: []
dependencies:
  - TASK-626
  - TASK-594
  - TASK-602
priority: high
ordinal: 627000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
AF-02 · Extraer el servicio del servidor Rust. Reutilizar runtime.inspect y distinguir sesión headless de ventana y WASM. Mostrar nivel, foco, revisión y acciones válidas sin inventar una segunda API.
editor-sdk-server, controlador de sesión y puentes del jugador
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-194, TASK-587
sonda/prueba.jsonl y dos sesiones con intentos distintos. Comprobar instancias, capas y LogicBinding en el tick inicial.
Fuente: Bevy-2D-R22-Rust.zip (AF-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una acción confirmada devuelve recibo y revisión. Una repetida no muta dos veces. Una revisión antigua se rechaza.
- [ ] #2 Enviar una cinta acotada y esperar evento con tiempo máximo. No exigir una llamada por tick ni permitir declarar victoria.
- [ ] #3 Inspección y GUI coinciden después de pausar y avanzar una vez. Cerrar sesión invalida las solicitudes pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Sesión real conectada a runtime.inspect sin segunda API: servicio extraído de editor-sdk-server a runtime_service.rs (librería editor-bevy, mismo contrato JSON) y forma compartida en runtime_inspect.rs (compila wasm32). RED previo: inspect sin session_kind/revisión y step repetido mutaba dos veces. Verde: acción confirmada con recibo+revisión, repetición idempotent_replay sin mutar, revisión antigua → revision_conflict; runtime.tape acotada (≤100k, max_ticks, wait_for_kind con timeout) sin declarar victoria; pausa/step_once espejo de la GUI PlaySession con valid_actions coherentes; cerrar sesión invalida pendientes y la segunda sesión queda intacta con su initial_tick. Verificado supervisor: test wire runtime_inspect627 verde (tras recompilar el binario hermano editor-sdk-server; la primera corrida usó un binario obsoleto de target/debug y dio session_kind Null). Commit feca5c7. NOT_RUN: ejecución WASM/navegador de la proyección (sin seam wasm_preview→PlaySession; cablearlo toca preview_runtime, fuera de reserva), ventana play-window en vivo (mismo registro probado vía app nativa), replay de los 8 niveles LUMI (el checkout no trae scenes/scripts de examples/lumi para reejecutarlo), layers en inspect (SceneDocument no las porta; declarado).
<!-- SECTION:FINAL_SUMMARY:END -->
