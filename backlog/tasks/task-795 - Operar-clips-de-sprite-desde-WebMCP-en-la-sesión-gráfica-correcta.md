---
id: TASK-795
title: Operar clips de sprite desde WebMCP en la sesión gráfica correcta
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T10:46:06Z'
updated_date: '2026-12-30T03:12:35Z'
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
ordinal: 795000
workflow_history:
  - at: '2026-12-29T10:46:06Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
La familia figura en el inventario general y MCP, pero falta en el catálogo WebMCP generado. Acotar el primer recorrido a anim.clip_list, anim.clip_upsert, anim.assign y anim.marker_add.

Reutilizar TASK-193, TASK-730, TASK-196, TASK-508. Punto de entrada en frontend/src/services/webmcp-adapter.ts.

Un responsable por tarea. Coordinar cambios compartidos antes de escribir. Mantener el dominio en Rust y los adaptadores existentes. Verificar sobre la misma revisión con datos reproducibles y lectura posterior del efecto. Indicar comando, destino, evidencia y límites. No contar una operación ausente como éxito.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El recorrido funciona con el navegador real y el adaptador registrado por la aplicación. Renombrar el clip compartido y comprobar marcadores y asignaciones después de recargar.
- [ ] #2 Confrontar efecto y error tipado con GUI y MCP desde la misma entrada inicial. Derivar nombres del inventario Rust y verificar coherencia con el generador.
- [ ] #3 Probar permiso insuficiente, cambio de sesión y revisión caducada. Ninguna afecta al documento. Una operación restante sin ejecutar se identifica por canal.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-30T03:12:35Z

---

Reserved by mcode-goal on branch mcode/task-795 (worktree /var/tmp/mcode-795) from origin/main 9a2f53c. Sister lane to TASK-796: anim.clip_list/clip_upsert/assign/marker_add over the graphic session.

---
<!-- COMMENTS:END -->
