---
id: TASK-764
title: Revisar el empaquetado y sus páginas en Atlas a ventana completa
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:57Z'
updated_date: '2026-12-29T12:42:20Z'
labels:
  - estudios-2d
  - atlas
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-bevy/src/wasm_atlas_studio.rs
priority: high
ordinal: 764000
workflow_history:
  - at: '2026-12-29T10:45:57Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El plan calculado apenas se distingue de las opciones y puede confundirse con una textura escrita.

Reutilizar TASK-220, TASK-221, TASK-310, TASK-385. Punto de entrada en frontend/src/components/AtlasStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Fuentes a la izquierda, hojas ampliables al centro y opciones a la derecha. Selección recíproca entre fuente y rectángulo. Mostrar ocupación, coordenadas y plan pendiente de recalcular.
- [ ] #2 Comparar la huella y coordenadas del plan Rust para hero 32 × 24 y tile 16 × 24 con margen 2. La referencia produjo 56 × 28 y 73,5 %. Explicar toda variación.
- [ ] #3 Verificar MaxRects, Grid, varias hojas y límites excedidos. Undo recupera el plan anterior. Identificar cuándo aún faltan píxeles o archivos.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T12:42:20Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 2, tras TASK-758; worktree aislado /var/tmp/mcode-764; no duplicar.

---
<!-- COMMENTS:END -->
