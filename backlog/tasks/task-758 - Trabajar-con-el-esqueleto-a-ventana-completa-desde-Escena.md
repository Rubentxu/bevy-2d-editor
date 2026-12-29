---
id: TASK-758
title: Trabajar con el esqueleto a ventana completa desde Escena
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T10:45:55Z'
updated_date: '2026-12-29T12:32:38Z'
labels:
  - estudios-2d
  - rig
  - agent-first
dependencies: []
references:
  - frontend/src/components/RigStudioPanel.tsx
  - frontend/src/components/AppShell.tsx
  - frontend/src/editorModeBridge.ts
priority: high
ordinal: 758000
workflow_history:
  - at: '2026-12-29T10:45:55Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El panel reúne pose y tiempo en una columna. La primera vista usa el esqueleto como centro y abre la vía de retorno para otros estudios.

Reutilizar TASK-218, TASK-237, TASK-347, TASK-551. Punto de entrada en frontend/src/components/RigStudioPanel.tsx.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito. Esta primera ventana establece el acceso y retorno compartido que consumen los demás estudios, sin trasladar el adaptador DOM experimental a producción.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En biped 180 se ven 17 huesos, árbol, visor FK e inspector. Seleccionar hand_left y editar rotación se refleja en árbol y visor. Volver conserva entidad y encuadre.
- [x] #2 Comparar rig.create, rig.set_bone_rotation y rig.get con la GUI sobre la misma plantilla. Undo recupera la pose previa y un hueso inexistente no muta.
- [x] #3 Entrar desde menú y teclado. Un cambio sucio cancelado conserva sesión y foco. Probar a 1280 × 720 y 1500 × 960 sin superponer el editor de escena.
- [x] #4 La ruta de entrada y regreso admite otro estudio en la misma sesión sin duplicar modos ni introducir estado de dominio en TypeScript. Probar un segundo destino con el Atlas existente.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-758. Implementacion en commit f6ad3b9, integrada en main 9b65375. StudioWindow compartido (rig|atlas|sprite) con retorno, foco, guarda de borrador sucio y Escape; RigStudioPanel con layout arbol/visor/inspector y ejes FK; Rust editor-model rig_studio world_frames + wasm_rig_studio fk_json rotation por hueso. Verificacion independiente supervisora en /var/tmp/mcode-758: cargo test -p editor-model --lib rig_studio --locked = 12 passed, 0 failed; Playwright focal npx playwright test --config=playwright.task758.config.ts tests/task758-studio-window.spec.ts --workers=1 con CARGO_TARGET_DIR exportado = 5 passed, 0 failed. Worker reporto tsc 0, prettier OK, npm run lint new=0, regresion estudios/menus 11/11, orphans/inventory/budget PASS, inventory.test.mjs 126/126. Refresco de pin TASK-478 (full 192->193) y budget-baseline.json. Limite: el spec no se ejecuto en el cohort Full sobre :5173 compartido; gates globales quick/contracts/full NOT_RUN en esta tarea.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:46Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-758; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Ventana completa de Rigging con StudioWindow compartido, layout arbol/visor/inspector, ejes FK desde Rust y retorno/foco/borrador sucio; paridad GUI-CLI, Undo y segundo destino Atlas verificados (Playwright 5/5, Rust 12/12), integrado en main 9b65375.
<!-- SECTION:FINAL_SUMMARY:END -->
