---
id: TASK-772
title: Trazar y corregir una colisión sobre la silueta del sprite
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:59Z'
updated_date: '2026-12-29T22:01:18Z'
labels:
  - estudios-2d
  - física
  - agent-first
dependencies:
  - TASK-758
references:
  - crates/editor-model/src/physics.rs
  - crates/editor-bevy/tests/physics_studio_command.rs
priority: high
ordinal: 772000
workflow_history:
  - at: '2026-12-29T10:45:59Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El modelo de geometría y la orden reversible carecen de un espacio de autoría visual dedicado.

Reutilizar TASK-223. Punto de entrada en crates/editor-model/src/physics.rs.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir Colisiones a ventana completa desde un sprite asimétrico. Superponer contorno, simplificación y piezas convexas. Mover un vértice, recalcular y deshacer como una operación.
- [ ] #2 Contrastar SetPhysicsStudioState y su ruta agéntica sobre la misma revisión. Comparar geometría, is_stale y bake_hash. Convertir Y solo una vez.
- [ ] #3 Una forma no válida conserva el último resultado válido y explica el vértice. Al reabrir coinciden pivote, escala y piezas. Excluir simulación de cuerpos rígidos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T22:01:18Z

---

Reserva mcode-goal en rama mcode/task-772 (worktree /var/tmp/mcode-772, base origin/main). Alcance: AC1-3 Colisiones a ventana completa sobre la silueta; paridad SetPhysicsStudioState/agéntica con Y una sola vez; forma inválida conserva último válido. Dominio Rust PhysicsStudio existente; sin simulación de cuerpos rígidos.

---
<!-- COMMENTS:END -->
