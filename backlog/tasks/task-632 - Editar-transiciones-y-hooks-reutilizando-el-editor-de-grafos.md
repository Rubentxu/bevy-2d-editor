---
id: TASK-632
title: Editar transiciones y hooks reutilizando el editor de grafos
status: Done
assignee: []
created_date: '2026-12-27T20:18:56Z'
updated_date: '2026-12-28T00:04:53Z'
labels: []
dependencies:
  - TASK-630
  - TASK-593
priority: medium
ordinal: 632000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SES-03 · Separar topología de pantalla, reglas de campaña y grafo de comportamiento. Reutilizar validación de conexiones y edición reversible.
GraphKernel, vistas de flujo y enlaces de Logic Bricks
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-24, TASK-232, TASK-255
R20 y demo reproducible con inspector.
Fuente: Bevy-2D-R22-Rust.zip (SES-03), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Conectar entrada, carga, ready, salida y liberación con condiciones tipadas. Un error identifica origen y destino.
- [ ] #2 Editar, deshacer y reabrir preserva el flujo y los grafos legacy.
- [ ] #3 Enemigo en patrulla y personaje en salto mantienen estados independientes. Al salir no se reactivan hooks viejos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Transiciones y hooks editables sobre el grafo con separación topología/reglas/comportamiento: ScreenTopology consumida por valor sin segundo DFS, CampaignRule con TypedCondition referenciada por id (condición efectiva edge∧regla), grafos legacy intactos validados en scratch vía GraphKernel. Verde: cadena entrada→carga→ready→salida→liberación con condiciones tipadas y errores que nombran origen→destino y la regla; hook fantasma nombra hook/grafo/nodo; editar/deshacer/rehacer con snapshot whole-document y reapertura preservando flujo y grafos legacy (JSON viejo parseable con serde(default)); HookRuntime por intento con enemigo en patrulla y personaje en salto independientes, exit+release descartan y el disparo con intento antiguo se rechaza (StaleAttempt). Frontend: espejo TS + inspector en LogicGraphEditor verificado por sonda node (10 checks). Verificado supervisor: transition_hooks 5/5. Commit d11e0a3. NOT_RUN: render del inspector en navegador/GUI (lógica vía sonda), integración runtime con screen_flow/preview (ScreenTopology::from_pairs listo para cablear), export WASM, gates PipelineK.
<!-- SECTION:FINAL_SUMMARY:END -->
