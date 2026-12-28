---
id: TASK-652
title: Convertir las entradas de step y run a comandos Rust
status: Done
assignee: []
created_date: '2026-12-28T09:36:26Z'
updated_date: '2026-12-28T11:31:54Z'
labels:
  - r24
  - r24-16
  - sesion
dependencies:
  - TASK-647
priority: medium
ordinal: 652000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-16 · Dos métodos interpretan parámetros JSON y repiten la decisión de conservar o sustituir el control mantenido.
Decodificar en el borde una petición tipada compartida con límites por operación. Conservar la diferencia entre entrada ausente y neutra y la política de revisión aprobada.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:564
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Omitir input mantiene el control y enviar un objeto vacío lo libera en ambos métodos.
- [x] #2 Un booleano inválido o exceso de ticks conserva estado y revisión y devuelve invalid_input.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
AdvanceRequest/AdvanceKind tipados compartidos por step/run (ausente/null conserva, {} libera; caps por operación; precedencias de revisión/idempotencia 647/648 conservadas). Evidencia: runtime_inspect627 -> 12 passed y runtime_batch628 -> 3 passed (supervisor reverificó el fichero principal). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
