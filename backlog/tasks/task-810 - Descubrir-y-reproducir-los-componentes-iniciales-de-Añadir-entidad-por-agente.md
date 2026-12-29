---
id: TASK-810
title: Descubrir y reproducir los componentes iniciales de Añadir entidad por agente
status: In Progress
assignee:
  - mcode-goal
created_date: '2026-12-29T11:07:20Z'
updated_date: '2026-12-29T11:59:51Z'
labels:
  - estudios-2d
  - agent-first
  - validación
dependencies: []
references:
  - frontend/src/services/webmcp-adapter.ts
  - frontend/tests/webmcp-real-session.spec.ts
  - crates/editor-protocol/capabilities.json
  - frontend/src/components/HierarchyPanel.tsx
priority: high
ordinal: 810000
workflow_history:
  - at: '2026-12-29T11:07:20Z'
    status: To Do
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
En Chromium 158, el botón de añadir entidad creó Transform2D y Sprite2D. WebMCP entity.create con nombre produjo components vacío. Con las entradas explícitas coincidieron los componentes. Es una diferencia de intención y valores por defecto. Conservar el alta vacía para sus consumidores. Ampliación de TASK-729 y TASK-783.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Distinguir en el descubrimiento alta vacía y creación con los valores iniciales de la GUI. Permitir resolver esa composición desde Rust sin copiar defaults a TypeScript ni exigir una entidad previa como muestra.
- [ ] #2 Desde copias vacías crear por GUI, WebMCP y un adaptador nativo. Comparar esquema y valores completos ignorando solo IDs y nombre dados por el usuario. Reabrir y repetir.
- [ ] #3 La invocación mínima histórica conserva el contrato. Un componente inválido no deja escritura parcial. Una respuesta Completed con ok falso falla la prueba. Probar undo y coste de una creación declarativa.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:51Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-810; no duplicar.

---
<!-- COMMENTS:END -->
