---
id: TASK-176
title: MCP y descubrimiento progresivo
status: Done
assignee: []
created_date: '2026-12-23T14:40:02Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-174
priority: high
type: task
ordinal: 176000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Evaluar rmcp; exponer discover, describe, inspect y operaciones acotadas; stdio local inicialmente; consultas paginadas y filtros.
Anclajes: editor-protocol; catálogo de capacidades.
Reconciliar antes de crear: TASK-45. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A06 de bevy2d-agent-first-backlog.zip (proposals/A06.md, intake.json). La clave A06 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cliente MCP real descubre tipos y modifica proyecto autorizado; respuestas acotadas; paridad con CLI y errores estructurados.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Servidor MCP stdio (editor-mcp-server) con rmcp 1.8.0 desde cache local, features minimas server/transport-io/schemars, resolucion offline verificada: initialize/ping/tools/list/tools/call con descubrimiento progresivo (discover con filtros y paginacion por cursor, describe, inspect acotado) y operaciones scene.create/get/save/list delegando en FilesystemProjectStore TASK-172 con la misma semantica y errores estructurados (not_found/already_exists/revision_conflict/invalid_input/store_error). Cotas: list default 20/max 100, inspect 100/pagina, save rechaza >1MiB, autorizacion por unico --project-dir de arranque. Inventario TASK-171 actualizado con 7 entradas editor-mcp/* via generador dorado. Evidencia reejecutada por el supervisor con bld: test cliente JSON-Rpc real PASS 1/1 (initialize->tools/list 7->discover paginado->create/save->inspect/get/list con bytes en disco y errores estructurados), sin regresion en scene_cli 5/5 ni inventario 4/4. Commit e3f1627 en main local, sin push. Limites: paginacion en memoria a esta escala; concurrencia entre procesos protegida solo por revision optimista.
<!-- SECTION:FINAL_SUMMARY:END -->
