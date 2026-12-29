---
id: TASK-763
title: Dibujar un sprite por capas y fotogramas a ventana completa
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:56Z'
updated_date: '2026-12-29T13:28:04Z'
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
- [x] #1 Dibujo centrado con zoom, pincel, borrado, relleno, simetría, opacidad y tira de fotogramas. Cambiar escala no cambia píxeles ni desplaza la celda pulsada.
- [x] #2 Reproducir 8 × 8 a 12 FPS con dos cuadros en GUI y lote de sprite. Comparar píxeles, capas, duración, JSON exportado y estado tras Undo y Redo.
- [x] #3 Comprobar límites del lienzo, pérdida de captura del puntero, cambio de capa y reapertura. Proteger los cambios antes de New sprite.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-763 (goal tg_lm5nlsvtramy8ngr3b). Implementación integrada en main 74172c7 (feat(sprite): draw layered frames in a full-window Sprite Studio (TASK-763)); commit worker 9f62bf9. Ventana completa Sprite Studio con lienzo centrado/zoom, pincel, borrado, relleno, simetría, opacidad y tira de fotogramas; bridge Rust wasm_sprite_studio (sprite_studio_set_frame_duration y límites de lienzo), engine-bridge, SpriteStudioPanel, spec task763-sprite-studio-window.spec.ts en proyecto serial de full y config focal playwright.task763.config.ts. Evidencia AC1-AC3: Playwright focal en árbol fusionado f80d160 -> 3 passed (20.5s); regresión estudios sprite-studio.spec.ts + task347-studio-menu-modes + task758-studio-window -> 10 passed (42.8s); inventory.test.mjs -> 126 passed/0 failed (308s); budget.mjs --check PASS (specs 287/287, rust 247, configs 91, unref 75, orphans 0); orphans.mjs/inventory.mjs PASS; blob crates/editor-bevy/src/wasm_sprite_studio.rs idéntico 4b024df al worker; worker: cargo test -p editor-bevy --lib wasm_sprite_studio -> 1 passed (studio_canvas_limits_reject_zero_and_oversized_requests), build editor-scene-cli OK, tsc 0, eslint-ratchet new=0, wasm packaging verificado con sprite_studio_set_frame_duration. Límites: NOT_RUN PipelineK T4 completo, quick gate y cargo clippy; frontend/src/wasm es artefacto gitignored reconstruido con wasm-build ensure.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T12:34:03Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 2, tras TASK-758; worktree aislado /var/tmp/mcode-763; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Sprite Studio a ventana completa (dibujo por capas/fotogramas, zoom, herramientas, límites y guardas) con bridge Rust y wasm; integrado 74172c7; Playwright focal 3/3, regresión estudios 10/10, inventory.test 126/126 y budget PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
