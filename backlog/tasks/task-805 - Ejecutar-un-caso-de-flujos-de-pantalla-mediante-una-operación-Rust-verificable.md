---
id: TASK-805
title: Ejecutar un caso de flujos de pantalla mediante una operación Rust verificable
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:09Z'
updated_date: '2026-12-31T07:47:41Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/screen_flow.rs
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: medium
ordinal: 805000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Falta una garantía común de extremo a extremo para validar y cambiar una transición de pausa. Aprovechar las órdenes, generadores o lotes existentes antes de añadir identificadores.

Reutilizar TASK-568, TASK-238, TASK-625. Punto de entrada en crates/editor-bevy/src/screen_flow.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un consumidor Rust puede validar y cambiar una transición de pausa sin conducir la GUI. Descubrimiento describe entrada, efecto, permisos y restricciones. Una solicitud de dominio por lote y una lectura bastan en la ruta normal.
- [ ] #2 Con el mismo caso comparar configuración y destino resuelto entre servicio Rust, CLI, servidor SDK, MCP y Code Mode. En WebMCP verificar la sesión compatible o la entrega al host cuando requiere archivos. Acreditar por separado cada canal aplicable.
- [ ] #3 Repetir con entrada inválida, revisión caducada cuando proceda y permisos insuficientes. Sin escrituras parciales ni nuevas capacidades de filesystem en navegador. Rechazos equivalentes y lectura posterior independiente.
<!-- AC:END -->
