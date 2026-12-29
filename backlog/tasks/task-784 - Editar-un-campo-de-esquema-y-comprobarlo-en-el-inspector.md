---
id: TASK-784
title: Editar un campo de esquema y comprobarlo en el inspector
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:03Z'
updated_date: '2026-12-29T14:06:01Z'
labels:
  - estudios-2d
  - componentes
  - agent-first
dependencies: []
references:
  - frontend/src/components/SchemaAuthoringPanel.tsx
  - frontend/src/components/InspectorPanel.tsx
priority: medium
ordinal: 784000
workflow_history:
  - at: '2026-12-29T10:46:03Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La autoría del esquema y la modificación del valor de una entidad necesitan ámbitos inequívocos.

Reutilizar TASK-725, TASK-729. Punto de entrada en frontend/src/components/SchemaAuthoringPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir el esquema desde un componente y volver a la misma entidad. Mostrar claramente el alcance del cambio y los valores que quedarían inválidos.
- [ ] #2 Contrastar component.schemas y component.set_field con el tipo Rust expuesto tras recargar. Rechazar tipos incompatibles en ambas rutas.
- [ ] #3 Una revisión antigua no borra campos ni datos desconocidos. Un tipo sin editor soportado queda consultable con un diagnóstico.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T14:06:01Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 4; worktree aislado /var/tmp/mcode-784; no duplicar.

---
<!-- COMMENTS:END -->
