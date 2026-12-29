---
id: TASK-763
title: Dibujar un sprite por capas y fotogramas a ventana completa
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:56Z'
updated_date: '2026-12-29T12:34:03Z'
labels:
  - estudios-2d
  - sprite
  - agent-first
dependencies:
  - TASK-758
references:
  - frontend/src/components/SpriteStudioPanel.tsx
  - crates/editor-bevy/src/wasm_sprite_studio.rs
priority: high
ordinal: 763000
workflow_history:
  - at: '2026-12-29T10:45:57Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El lienzo compite con creación, herramientas y capas en el panel existente.

Reutilizar TASK-222, TASK-347. Punto de entrada en frontend/src/components/SpriteStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dibujo centrado con zoom, pincel, borrado, relleno, simetría, opacidad y tira de fotogramas. Cambiar escala no cambia píxeles ni desplaza la celda pulsada.
- [ ] #2 Reproducir 8 × 8 a 12 FPS con dos cuadros en GUI y lote de sprite. Comparar píxeles, capas, duración, JSON exportado y estado tras Undo y Redo.
- [ ] #3 Comprobar límites del lienzo, pérdida de captura del puntero, cambio de capa y reapertura. Proteger los cambios antes de New sprite.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T12:34:03Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 2, tras TASK-758; worktree aislado /var/tmp/mcode-763; no duplicar.

---
<!-- COMMENTS:END -->
