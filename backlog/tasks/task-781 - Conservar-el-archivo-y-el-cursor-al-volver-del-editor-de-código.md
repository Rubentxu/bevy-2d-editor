---
id: TASK-781
title: Conservar el archivo y el cursor al volver del editor de código
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:02Z'
updated_date: '2026-12-30T10:34:12Z'
labels:
  - estudios-2d
  - código
  - agent-first
dependencies: []
references:
  - frontend/src/components/CodeEditor.tsx
  - frontend/src/components/AppShell.tsx
priority: medium
ordinal: 781000
workflow_history:
  - at: '2026-12-29T10:46:02Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Ampliar la superficie actual puede cubrir los diálogos de salida y perder el borrador.

Reutilizar TASK-492, TASK-510, TASK-551. Punto de entrada en frontend/src/components/CodeEditor.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir archivo a ventana completa, editar y cambiar de herramienta. Cancelar mantiene cursor, selección y borrador. Guardar y volver recupera el archivo.
- [ ] #2 La lectura por el agente tras guardar coincide con el contenido y la revisión persistidos. Cambiar la vista no concede ejecución de código.
- [ ] #3 Simular conflicto externo y fallo de escritura. Mantener el borrador y devolver foco al editor. Probar Escape y navegación solo por teclado.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T10:34:12Z

---

Reserved by mcode-goal on branch mcode/task-781 (worktree /var/tmp/mcode-781) for TASK-781 implementation. Base origin/main 6d0fb71.

---
<!-- COMMENTS:END -->
