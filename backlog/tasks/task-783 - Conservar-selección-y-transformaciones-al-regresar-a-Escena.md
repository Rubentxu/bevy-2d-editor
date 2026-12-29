---
id: TASK-783
title: Conservar selección y transformaciones al regresar a Escena
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:03Z'
updated_date: '2026-12-29T23:37:54Z'
labels:
  - estudios-2d
  - escena
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/HierarchyPanel.tsx
  - frontend/src/components/InspectorPanel.tsx
  - frontend/src/components/AppShell.tsx
priority: high
ordinal: 783000
workflow_history:
  - at: '2026-12-29T10:46:03Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los estudios especializados no deben romper el ciclo básico de seleccionar, mover e inspeccionar.

Reutilizar TASK-97, TASK-114, TASK-729. Punto de entrada en frontend/src/components/HierarchyPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Seleccionar por viewport y jerarquía, mover con gizmo, modificar un componente y volver de un estudio. Transformación, cámara y selección se recuperan sin aplicar dos veces el movimiento.
- [ ] #2 Comparar entity.get y component.set_field con la edición gráfica de la misma entidad bajo padre transformado. Un gesto produce una unidad deshacible.
- [ ] #3 Comprobar teclado, zoom, entidad borrada y puente caído. Si falla añadir un componente, no mostrar éxito hasta verificarlo en el snapshot.
<!-- AC:END -->
