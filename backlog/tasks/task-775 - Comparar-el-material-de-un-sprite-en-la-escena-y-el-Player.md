---
id: TASK-775
title: Comparar el material de un sprite en la escena y el Player
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:00Z'
updated_date: '2026-12-30T09:13:54Z'
labels:
  - estudios-2d
  - materiales
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/sprite_materials.rs
  - frontend/src/components/InspectorPanel.tsx
priority: medium
ordinal: 775000
workflow_history:
  - at: '2026-12-29T10:46:00Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Un recurso generado puede perder su efecto al salir de la vista previa.

Reutilizar TASK-58, TASK-68, TASK-584. Punto de entrada en crates/editor-bevy/src/sprite_materials.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el inspector abrir la comparación de destello y disolución en el mismo fotograma y recuperar la selección al cerrar.
- [ ] #2 Fijar parámetros y tiempo por la ruta de componentes Rust y por GUI. Comparar recurso y parámetros serializados con los del Player.
- [ ] #3 Acreditar el resultado visual de un preset en dos tiempos. Una textura ausente señala el recurso y el destino afectado. No ofrecer un editor arbitrario de shaders.
<!-- AC:END -->
