---
id: TASK-764
title: Revisar el empaquetado y sus páginas en Atlas a ventana completa
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:57Z'
updated_date: '2026-12-29T13:05:40Z'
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
- [x] #1 Fuentes a la izquierda, hojas ampliables al centro y opciones a la derecha. Selección recíproca entre fuente y rectángulo. Mostrar ocupación, coordenadas y plan pendiente de recalcular.
- [x] #2 Comparar la huella y coordenadas del plan Rust para hero 32 × 24 y tile 16 × 24 con margen 2. La referencia produjo 56 × 28 y 73,5 %. Explicar toda variación.
- [x] #3 Verificar MaxRects, Grid, varias hojas y límites excedidos. Undo recupera el plan anterior. Identificar cuándo aún faltan píxeles o archivos.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-764. Worker commit 6d46ac6, fusión limpia 0d06c3f e integración en main 2d8468e. AtlasStudioPanel workbench 3 paneles (fuentes|hojas|opciones), selección recíproca, ocupación calculada en Rust (wasm_atlas_studio occupancy via AtlasPlan::occupancy), estado plan pendiente/vigente, zoom de hojas, aviso de píxeles/archivos pendientes; test Rust task764_reference_hero_tile_footprint_and_occupancy. Verificación independiente supervisora en /var/tmp/mcode-integ-764: cargo test -p editor-model --test atlas_packing --locked = 16 passed, 0 failed; npx playwright test --config=playwright.task764.config.ts --workers=1 = 3 passed (20.6s) con wasm reconstruido; orphans/budget PASS. Worker reporto tsc 0, prettier OK, eslint-ratchet new=0, regresión atlas/estudio 11/11, inventory.test.mjs 126 pass; counts 285/285 specs, configs 88, unref 73. Límite: full cohort sobre :5173 y gates globales quick/contracts/full NOT_RUN; CLI atlas-pack usado del target compartido (sin cambios en editor-application).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T12:42:20Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 2, tras TASK-758; worktree aislado /var/tmp/mcode-764; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Atlas a ventana completa con workbench de 3 paneles, selección recíproca, ocupación en Rust, plan pendiente/vigente y zoom; plan Rust hero 32x24 + tile 16x24 margen 2 verificado contra CLI (56x28, 73.5%) y AC3 MaxRects/Grid/varias hojas/límites/Undo; Playwright 3/3 y Rust 16/16, integrado en main 2d8468e.
<!-- SECTION:FINAL_SUMMARY:END -->
