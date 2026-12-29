---
id: TASK-810
title: Descubrir y reproducir los componentes iniciales de Añadir entidad por agente
status: Done
assignee:
  - mcode-goal
created_date: '2026-12-29T11:07:20Z'
updated_date: '2026-12-29T13:44:57Z'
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
- [x] #1 Distinguir en el descubrimiento alta vacía y creación con los valores iniciales de la GUI. Permitir resolver esa composición desde Rust sin copiar defaults a TypeScript ni exigir una entidad previa como muestra.
- [x] #2 Desde copias vacías crear por GUI, WebMCP y un adaptador nativo. Comparar esquema y valores completos ignorando solo IDs y nombre dados por el usuario. Reabrir y repetir.
- [x] #3 La invocación mínima histórica conserva el contrato. Un componente inválido no deja escritura parcial. Una respuesta Completed con ok falso falla la prueba. Probar undo y coste de una creación declarativa.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Cierre TASK-810 (goal tg_lm5nlsvtramy8ngr3b). Integrada en main 0759f89 (feat(scene): entity creation templates resolved in Rust with cross-surface parity (TASK-810)); commit worker 6c02f71. Plantillas de creación de entidad (empty/visible) resueltas en Rust (crates/editor-model/src/entity_template.rs), expuestas en inventario/capabilities (entity.templates, 78 entradas CLI), scene_cli/entity, authoring, processor y editor-mcp-server; puente wasm entity_create_templates; WebMCP adapter/catalog con entity.templates y create con template; spec task810-entity-create-parity.spec.ts en full serial + config focal playwright.task810.config.ts; pins inventario y budget refrescados (counts 288/288, rust 247, configs 92, unref 76, union full 197). Evidencia AC1-AC3 (verificador independiente en árbol f9f6bf0): wasm ensure exit 0 (d.ts exporta entity_create_templates); cargo test -p editor-model --lib entity_template -> 5 passed; editor-protocol -> 9+4+8+1 passed; editor-bevy --bin editor-mcp-server -> 10 passed; editor-application --test scene_cli -> 8/8 passed tras reconstruir editor-scene-cli de editor-bevy (el binario stale del target compartido causaba 2 fallos; no defecto de producto); Playwright focal con Chrome for Testing 161 y EDITOR_SCENE_CLI -> 2 passed (22.8s) incluyendo GUI, WebMCP CDP real y CLI nativo; regresión webmcp-real-session -> 3 passed (17.2s); tsc --noEmit 0; node-proofs quick PASS; inventory.test.mjs -> 126/126 (284s); budget/orphans/inventory PASS. Límites: NOT_RUN PipelineK T4; hallazgo de entorno: resolveSceneCli no honra CARGO_TARGET_DIR (requiere EDITOR_SCENE_CLI si el target es externo) y los binarios compartidos pueden quedar stale; Chrome 151 no existe en la máquina, se usó Chrome 161 (chromium-1260).
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-29T11:59:51Z

---

Reserva mcode-goal (goal tg_lm5nlsvtramy8ngr3b): lote 1 de ejecucion del backlog importado; worktree aislado /var/tmp/mcode-810; no duplicar.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Plantillas de alta de entidad empty/visible resueltas en Rust y paridad GUI/WebMCP/CLI verificada (Playwright focal 2/2, scene_cli 8/8, inventory.test 126/126); integrada 0759f89 y cerrrada con evidencia.
<!-- SECTION:FINAL_SUMMARY:END -->
