---
id: TASK-806
title: Examinar el efecto de recogida sin cambiar la simulación
status: To Do
assignee: []
created_date: '2026-12-29T10:46:09Z'
labels:
  - estudios-2d
  - efectos
  - agent-first
dependencies:
  - TASK-788
references:
  - crates/gameplay-runtime/src/collision.rs
  - frontend/src/components/RuntimePreviewInspector.tsx
priority: medium
ordinal: 806000
workflow_history:
  - at: '2026-12-29T10:46:09Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PickupBurst es un efecto de juego concreto. Es la prueba mínima para evaluar una futura herramienta de partículas.

Reutilizar TASK-569, TASK-655. Punto de entrada en crates/gameplay-runtime/src/collision.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Aislar una recogida en la repetición y observar origen, instante y desaparición del efecto. Identificar con claridad el alcance de esta visualización.
- [ ] #2 Comparar con la misma cinta y semilla la simulación con y sin presentación de las partículas. Coinciden puntuación, tick, estado y consumo del objeto.
- [ ] #3 Reiniciar limpia restos del efecto. Documentar lo que no se puede parametrizar sin inventar un sistema de emisores.
<!-- AC:END -->
