---
id: TASK-759
title: Recuperar distribución y foco por estudio sin perder la escena
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T19:31:28Z'
labels:
  - estudios-2d
  - navegación
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/Dock/DockLayout.tsx
  - frontend/src/components/AppShell.tsx
  - frontend/src/components/CommandPalette.tsx
priority: high
ordinal: 759000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Al alternar herramientas se pierde el contexto y los atajos pueden modificar la escena de fondo.

Reutilizar TASK-134, TASK-364, TASK-481, TASK-553. Punto de entrada en frontend/src/components/Dock/DockLayout.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Reordenar o plegar paneles en Rigging y volver mantiene su disposición propia. Restablecerla no cambia Escena. Ctrl+K muestra solo destinos disponibles o explica sus requisitos.
- [ ] #2 Cambiar foco, tema o disposición no altera el snapshot Rust, dirty, revisión ni historial de dominio. Un comando de sesión antigua no cambia el destino actual.
- [ ] #3 Prueba por teclado y lector de árbol accesible en ambos temas y al 200 %. Escape respeta el diálogo superior y restaura el invocador. Verificar foco visible y ausencia de doble despacho.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T19:31:28Z

---

Reserved by mcode-goal in worktree /var/tmp/mcode-759 branch mcode/task-759 (base origin/main 412c020). Focus: DockLayout/AppShell/CommandPalette per-studio layout+focus isolation (AC1-3). No push/close in this delegation.

---
<!-- COMMENTS:END -->
