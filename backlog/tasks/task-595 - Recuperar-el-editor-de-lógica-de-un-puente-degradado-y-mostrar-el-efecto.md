---
id: TASK-595
title: Recuperar el editor de lógica de un puente degradado y mostrar el efecto
status: To Do
assignee: []
created_date: '2026-12-27T20:13:11Z'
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
