---
id: TASK-770
title: Editar la topología de Mundo a ventana completa
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-29T21:29:58Z'
labels:
  - estudios-2d
  - mundo
  - agent-first
dependencies:
  - TASK-757
references:
  - frontend/src/components/WorldWorkspace.tsx
  - frontend/src/hooks/useWorldWorkspace.ts
priority: high
ordinal: 770000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Los paneles de entidad restan espacio a los niveles y dificultan leer enlaces y referencias rotas.

Reutilizar TASK-83, TASK-450, TASK-160. Punto de entrada en frontend/src/components/WorldWorkspace.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mostrar minimapa, políticas de disposición y enlaces dirigidos. Editar dos niveles, guardar, abrir uno por referencia y regresar conservando encuadre.
- [ ] #2 Comparar topología serializada con la obtenida por el servicio Rust. Una arista de edición no se presenta como transición jugable comprobada.
- [ ] #3 Eliminar el destino en otra revisión y comprobar aviso y conservación de cambios. Cancelar la salida impide la pérdida de datos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T21:29:58Z

---

Reserved by mcode-goal on branch mcode/task-770 (worktree /var/tmp/mcode-770) for implementation; no push.

---
<!-- COMMENTS:END -->
