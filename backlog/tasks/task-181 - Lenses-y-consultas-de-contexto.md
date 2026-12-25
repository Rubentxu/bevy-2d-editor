---
id: TASK-181
title: Lenses y consultas de contexto
status: Done
assignee: []
created_date: '2026-12-23T14:40:47Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-176
  - TASK-178
priority: medium
type: task
ordinal: 181000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Proyecciones gameplay, animation, level, visual, debug, testing y delivery; filtros y referencias navegables; no duplicar estado.
Anclajes: editor-application; editor-protocol.
Reconciliar antes de crear: TASK-44, TASK-53. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A11 de bevy2d-agent-first-backlog.zip (proposals/A11.md, intake.json). La clave A11 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Consulta focalizada sobre escena grande devuelve subconjunto correcto; medir tamaño frente a snapshot completo; capacidades coherentes.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Lentes de contexto como proyecciones puras sobre SceneDocument en editor-protocol (lenses.rs, sin estado duplicado ni caches): gameplay (game.* + LogicBinding + transform), animation (clips + Sprite2D enlazados), level (jerarquia + instancias), visual (sprites/material), debug (diagnosticos derivados del documento), testing (heuristica declarada sobre nombre+componentes) y delivery (capacidades available del inventario). Cada item lleva referencia navegable (entities/<id>, animation_clips/<name>, instances/<id>, capabilities/<id>) resoluble contra la fuente; filtros por nombre/componente y paginacion acotada offset/limit. Superficie sin GUI: tools MCP lens.list/lens.query en el servidor TASK-176 e inventario editor-lens/list|query (golden regenerado). Evidencia reejecutada por el supervisor con bld: tests lenses PASS 5/5 (escena de 601 entidades: consulta gameplay devuelve exactamente los 60 actores sin fugas, 25305 B frente a 267425 B del snapshot = 90,5% menos, referencias resuelven; coherencia inventario<->discover) mas editor-protocol y mcp_stdio en verde (worker). Commit afc8ff1 en main local, sin push. NOT_RUN declarados por ausencia de datos en el modelo: spawns/zonas, camara (no existe en editor-model) y eventos causales del harness (otra capa); constan en LensResult.notes sin datos inventados.
<!-- SECTION:FINAL_SUMMARY:END -->
