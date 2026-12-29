---
id: TASK-771
title: Regenerar una región reproducible y revisar sus diferencias
status: To Do
assignee: []
created_date: '2026-12-29T10:45:59Z'
labels:
  - estudios-2d
  - mundo
  - agent-first
dependencies:
  - TASK-770
  - TASK-768
references:
  - crates/editor-model/src/world_studio.rs
  - crates/editor-model/tests/world_studio.rs
priority: medium
ordinal: 771000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El generador ya dispone de semilla, versión, parámetros y capas. Hace falta inspeccionar el resultado antes de adoptarlo.

Reutilizar TASK-215, TASK-225. Punto de entrada en crates/editor-model/src/world_studio.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En Mundo elegir una región, comparar IntGrid, tiles y colocaciones y descartar sin modificar el documento.
- [ ] #2 Mismo manifiesto en GUI y generador Rust produce la misma huella canónica. Guardar el manifiesto basta para repetir el resultado.
- [ ] #3 Falta de semilla da error tipado. Una nueva semilla no reemplaza cambios manuales sin revisión de diferencias.
<!-- AC:END -->
