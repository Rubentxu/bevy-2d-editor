---
id: TASK-595
title: Recuperar el editor de lógica de un puente degradado y mostrar el efecto
status: Done
assignee: []
created_date: '2026-12-27T20:13:11Z'
updated_date: '2026-12-27T20:43:04Z'
labels: []
dependencies: []
priority: high
ordinal: 595000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
BR-05 · Mantener el manejo de ausencia de export y probar la mutación completa. E-014 es histórico. La declaración WASM actual sí contiene get_logic_graph.
useLogicGraph, EditorGateway, Inspector y pruebas E-014
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-70, TASK-73, TASK-156, TASK-570
bridge-call.test.ts, scripts GUI R17 y lección L9.
Fuente: Bevy-2D-R22-Rust.zip (BR-05), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Al simular ausencia de export se ve una causa y no se repite indefinidamente el error.
- [ ] #2 Al recuperar el puente el botón abre el grafo vinculado. Añadir componente exige comprobar tarjeta, campo y lectura del valor persistido.
- [ ] #3 Repetir tras recargar con teclado y registrar cualquier intento fallido.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Causa raíz: InspectorPanel jamás pasaba onOpenGraph a LogicBindingSection (botón Open Graph nunca renderizaba) + botón de cabecera con condición muerta; LogicGraphEditor conserva nodos obsoletos ante graph===null degradado (limpieza al picker). Ahora: ausencia get_logic_graph → salud unavailable con causa, banner único, 0 errores de hook en 3s, dedupe de notificaciones (proof bridge-call 100 asserts), recuperación abre el grafo vinculado y mutación Name de extremo a extremo tras recarga por teclado (9 intentos registrados, failed:[]). Verificado supervisor: node-proofs quick exit 0, tsc exit 0; spec worker PASS 27.3s puerto 53595. Commit 5491f4d (compartido con TASK-610 por carrera de índice).
<!-- SECTION:FINAL_SUMMARY:END -->
