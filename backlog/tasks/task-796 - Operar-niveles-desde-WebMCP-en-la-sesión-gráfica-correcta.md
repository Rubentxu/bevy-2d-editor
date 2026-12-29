---
id: TASK-796
title: Operar niveles desde WebMCP en la sesión gráfica correcta
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-29T13:45:56Z'
labels:
  - estudios-2d
  - webmcp
  - agent-first
dependencies: []
references:
  - frontend/src/services/webmcp-adapter.ts
  - frontend/tests/webmcp-real-session.spec.ts
  - scripts/generate-webmcp-catalog.py
  - crates/editor-protocol/src/inventory.rs
  - crates/editor-protocol/tests/capability_passport.rs
priority: high
ordinal: 796000
workflow_history:
  - at: '2026-12-29T10:46:07Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a asset.open, asset.create_tile_layer, asset.paint_tile y asset.erase_tile.

Reutilizar TASK-564, TASK-731, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Pintar en B con A abierto antes. Comprobar la celda tras reabrir y que A no cambia.
- [ ] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [ ] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T13:45:56Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 3; worktree aislado /var/tmp/mcode-796; no duplicar.

---
<!-- COMMENTS:END -->
