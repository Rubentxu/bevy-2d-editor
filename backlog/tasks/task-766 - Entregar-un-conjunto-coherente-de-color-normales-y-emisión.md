---
id: TASK-766
title: Entregar un conjunto coherente de color, normales y emisión
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:57Z'
updated_date: '2026-12-30T21:04:46Z'
labels:
  - estudios-2d
  - atlas
  - agent-first
dependencies:
  - TASK-764
references:
  - frontend/src/components/AtlasStudioPanel.tsx
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
priority: medium
ordinal: 766000
workflow_history:
  - at: '2026-12-29T10:45:58Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El mismo plan geométrico debe seguir siendo válido al publicar variantes de textura.

Reutilizar TASK-221, TASK-224, TASK-385. Punto de entrada en frontend/src/components/AtlasStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Elegir mapas y variante, revisar ausencias antes de escribir y señalar el destino efectivo de cada hoja.
- [ ] #2 Con atlas-pack-set comprobar coordenadas, pivotes, rotación y correspondencia entre mapas mediante lectura del manifiesto y píxeles de prueba asimétricos.
- [ ] #3 Una dimensión incompatible produce diagnóstico por fuente y conserva la entrega anterior. En web sin host no anunciar archivos generados.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T07:32:15Z

---

Reserva mcode-goal: implementa conjunto coherente color/normales/emisión (atlas-pack-set) sobre TASK-765, worktree /var/tmp/mcode-766 rama mcode/task-766.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 1783a6c2074a tree 6febf4d1e8c7; closed via scripts/backlog-close.mjs 2026-12-30. Integrated onto origin/main 92c4c33 (rebased 4 commits + fix 1783a6c declaring clippy too_many_arguments on test helpers). Conflicts resolved additively: budget-baseline.json + inventory.test.mjs (full union re-measured 218 via configProjects; budget refreshed from inventory(): specs 309/309, rust 260, configs 116/100 unreferenced; budget --check PASS). Focal re-executed on rebased tree: atlas_texture_set_coherence 4/4 PASS, task766-atlas-set-delivery spec 1/1 PASS, inventory TASK-478 8/8 PASS. Gates on HEAD 1783a6c2074a tree 6febf4d1e8c7: quick SUCCESS + contracts SUCCESS (receipts valid for HEAD+tree). opensandbox-provider-tests NOT_RUN 0/16 executed (TASK189_TEST_OPENSANDBOX_URL unset) — declared, never counted PASS.
<!-- SECTION:FINAL_SUMMARY:END -->
