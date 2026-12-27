---
id: TASK-615
title: Explicar en el grafo qué activó un movimiento o una animación
status: Done
assignee: []
created_date: '2026-12-27T20:16:03Z'
updated_date: '2026-12-27T23:02:13Z'
labels: []
dependencies:
  - TASK-612
priority: medium
ordinal: 615000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-06 · Reutilizar historial acotado y eventos de clips para relacionar sensor, condición, salida y efecto.
LogicGraphEditor, logic_activation y timeline
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-60, TASK-168, TASK-67
Grafo con conexión inválida, condición falsa y evento de aterrizaje.
Fuente: Bevy-2D-R22-Rust.zip (BR-06), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar un tick resalta nodos y conexiones y explica una condición falsa.
- [ ] #2 Un evento temporizado cambia de clip una vez y no escribe física desde render.
- [ ] #3 Exportar la misma explicación por consulta, sin registrar todos los ticks por defecto.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El grafo explica qué activó cada cosa sin segundo sistema de trazas: explain_activation (editor-model) proyecta los registros existentes (anillo ≤64 de LogicActivationEvent solo en flancos de sensor, SensorActivationLog de TASK-613, eventos de clip del timeline con marcador consumido-una-vez) y no muta nada. Verde: seleccionar tick resalta nodos/aristas y explica la condición falsa con valores (operador/umbral 0.5, entidades) y la conexión inválida a ghost; UI con selector de tick, resalte y panel espejo TS verificado por sonda node con el mismo JSON; evento temporizado deduplicado por (actuador,clip,tick) = exactamente 1 cambio de clip y advance_animation_clips sin escrituras físicas (grep vacío); exportar por consulta (to_json/botón) sin crecer el registro (100 pushes → anillo 64). Verificado supervisor: logic_activation 3/3. Commit c2b414c. NOT_RUN: Play WASM/GUI en navegador real (sin servidor levantado); export WASM get_logic_explanation_wasm pendiente porque editor-wasm estaba sucio por TASK-628 (vía editor_model + JSON en UI sí disponible); suite editor-bevy no enlazada por bin ajeno sin compilar de otra sesión.
<!-- SECTION:FINAL_SUMMARY:END -->
