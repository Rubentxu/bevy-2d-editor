---
id: TASK-615
title: Explicar en el grafo qué activó un movimiento o una animación
status: To Do
assignee: []
created_date: '2026-12-27T20:16:03Z'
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
