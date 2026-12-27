---
id: TASK-627
title: Conectar la sesión real a runtime.inspect desde GUI, CLI y Rust
status: To Do
assignee: []
created_date: '2026-12-27T20:17:59Z'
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
