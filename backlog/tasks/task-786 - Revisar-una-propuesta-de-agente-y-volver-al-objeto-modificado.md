---
id: TASK-786
title: Revisar una propuesta de agente y volver al objeto modificado
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:04Z'
updated_date: '2026-12-30T00:29:53Z'
labels:
  - estudios-2d
  - agentes
  - agent-first
dependencies: []
references:
  - frontend/src/components/PlaygroundPanel.tsx
  - frontend/src/components/ChangeWorkbenchPanel.tsx
  - frontend/src/components/AIAssistantPanel.tsx
priority: high
ordinal: 786000
workflow_history:
  - at: '2026-12-29T10:46:04Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Playground, asistente y Workbench deben permitir seguir una misma operación sin reescribirla ni confiar en un mensaje de éxito.

Reutilizar TASK-269, TASK-498, TASK-508, TASK-560. Punto de entrada en frontend/src/components/PlaygroundPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En la ventana de agente seleccionar una entidad, previsualizar cambios con diferencias por componente y saltar al objeto. Rechazar mantiene el estado inicial.
- [ ] #2 Aplicar con change_set.preview y change_set.apply, contrastar con lectura independiente. Indicar capacidad, revisión, permisos, coste en llamadas y error recuperable.
- [ ] #3 Al cambiar de sesión o alterar el documento entre revisión y aceptación, la propuesta caducada no escribe. Sin proveedor de IA, permitir el recorrido declarativo.
- [ ] #4 La propuesta declara alcance y la ruta autorizada. En Code Mode probar cancelación y denegación de escritura fuera de ámbito con el aislamiento existente. El código arbitrario no se ejecuta en el bucle de Bevy.
<!-- AC:END -->
