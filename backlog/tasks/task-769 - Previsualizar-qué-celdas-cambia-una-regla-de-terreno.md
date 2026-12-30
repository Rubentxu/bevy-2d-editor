---
id: TASK-769
title: Previsualizar qué celdas cambia una regla de terreno
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:58Z'
updated_date: '2026-12-30T08:07:46Z'
labels:
  - estudios-2d
  - mapa
  - agent-first
dependencies:
  - TASK-768
references:
  - frontend/src/components/AutoLayerPanel.tsx
  - frontend/src/components/TilesetPanel.tsx
  - crates/editor-model/src/world_studio.rs
priority: medium
ordinal: 769000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La intención pintada en IntGrid y la salida automática requieren vistas distinguibles.

Reutilizar TASK-96, TASK-225, TASK-564. Punto de entrada en frontend/src/components/AutoLayerPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Alternar entrada y resultado en el mismo encuadre. Una regla 3 × 3 destaca solo las celdas afectadas y permite cancelar antes de aplicar.
- [ ] #2 Una misma entrada y regla por Rust y GUI generan idénticas celdas. Repetir no acumula objetos ni modifica la capa manual.
- [ ] #3 Verificar bordes y conflicto de revisión. Deshacer restaura la regla anterior y su resultado tras reabrir.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T08:07:46Z

---

Reserva mcode-goal: worktree /var/tmp/mcode-769 rama mcode/task-769 desde origin/main; implementacion focal Rust+GUI preview terreno.

---
<!-- COMMENTS:END -->
