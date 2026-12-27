---
id: TASK-576
title: Resolver una sola vez el movimiento de cada actor en Play y simulación
status: To Do
assignee: []
created_date: '2026-12-27T14:54:26Z'
labels: []
dependencies: []
priority: high
ordinal: 576000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-02 · La ruta LogicBinding recibe Velocity y la de PlayerController aplica impulso. Evitar doble movimiento sin romper escenas previas.
gameplay-runtime y preview_runtime.rs. Reserva exclusiva del orden de sistemas.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-147, TASK-190, TASK-203, TASK-452, TASK-555
Trazas por tick, repetición y prueba de pulso sub-frame. Ejecutar explícitamente las pruebas ignoradas pertinentes.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-02), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Caracterizar jugador, lógica, ambos y ninguno. Elegir propietario explícito por actor. Ante ambigüedad pedir resolución antes de exportar, sin aplicar dos integradores.
- [ ] #2 Compartir entrada de acciones y paso fijo. Preservar tick y semántica legacy para jugadores existentes. Cambio de modo o reinicio limpia entradas y acumulador.
- [ ] #3 Prueba con orden de registro alterado y 30/60/144 FPS produce un efecto por pulso y no depende del render. Mantener TASK-555 y Forest sin reescribir sus expectativas.
<!-- AC:END -->
