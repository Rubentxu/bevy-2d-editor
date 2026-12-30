---
id: TASK-778
title: Probar y editar el flujo de menú y pausa en su propia ventana
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:01Z'
updated_date: '2026-12-30T10:12:54Z'
labels:
  - estudios-2d
  - interfaz
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-bevy/src/screen_flow.rs
  - crates/editor-bevy/tests/fixtures/screen_flow/flujo.json
priority: medium
ordinal: 778000
workflow_history:
  - at: '2026-12-29T10:46:01Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La configuración de pantallas necesita una representación que permita revisar destinos y orden de foco.

Reutilizar TASK-568, TASK-630. Punto de entrada en crates/editor-bevy/src/screen_flow.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar menú, pausa y ajustes en el grafo, modificar una transición válida y probar la navegación con teclado durante la previsualización.
- [ ] #2 Leer, validar y guardar ScreenFlowConfig mediante el mismo contrato Rust que consume el agente. Reabrir conserva orden y destino.
- [ ] #3 Un enlace roto identifica su origen y bloquea la escritura. Pausar, abrir ajustes, volver y reanudar conserva nivel y selección. No introducir otro sistema de UI.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T10:12:54Z

---

Reserved by mcode-goal in worktree /var/tmp/mcode-778 (branch mcode/task-778). Implementing screen-flow graph validation, Rust contract roundtrip, and Playwright preview navigation.

---
<!-- COMMENTS:END -->
