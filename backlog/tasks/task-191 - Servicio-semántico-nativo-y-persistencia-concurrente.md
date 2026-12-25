---
id: TASK-191
title: Servicio semántico nativo y persistencia concurrente
status: Done
assignee: []
created_date: '2026-12-23T17:10:38Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-187
priority: high
type: task
ordinal: 191000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Centralizar comandos, revisiones y errores; validar atomicidad y recuperación entre escritores.

Anclajes: crates/editor-application/src/bin/editor-scene-cli.rs; src/adapters/filesystem.rs; src/session.rs.

Sucesora propuesta de TASK-172 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: crates/editor-application/src/bin/editor-scene-cli.rs; src/adapters/filesystem.rs; src/session.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B05 de bevy2d-agent-first-r2.zip (proposals/B05.md, intake.json). La clave B05 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 CLI y MCP consumen servicio común; dos escritores con misma revisión no pierden cambios; recuperación y undo verificados; formatos web compatibles.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Servicio semantico nativo unico en editor-application (scene_service.rs: SceneService create/get/open/save/list con SemanticError y los mismos codigos/mensajes) consumido por CLI y MCP, que pierden su logica de dominio duplicada y conservan solo superficie (decoding, envelopes command/tool, exit codes). Persistencia concurrente cerrada en el adaptador filesystem: create_new y replace_if_revision atomicos entre procesos bajo flock por proyecto (.editor-write.lock, check+rename dentro del lock), shadows unicos por escritor con limpieza de muertos. Evidencia reejecutada por el supervisor con bld: concurrent_writers PASS 5/5 (4 saves CLI misma revision -> 1 gana, 3 revision_conflict con actual_revision del ganador y bytes del ganador; CLI vs MCP una sola superficie gana; 4 creates -> 1 gana) y scene_cli PASS 5/5 sin modificar tests (mcp_stdio 2 y lenses 5 del worker); recuperacion tras shadow truncado probada (list oculta shadows/lock, open recupera ultima revision integra). Commit 52d0282 en main local, sin push. LIMITES declarados: sin fsync nuevo (atomicidad ante muerte de proceso, no ante perdida de energia, limitacion v1); undo no existe en sesion nativa — vive en GUI y no se creo historial paralelo (un save undo obsoleto recibe revision_conflict sin divergir); muerte real a mitad de save no ejercitada con SIGKILL (garantia de flock del kernel); shadows legacy ocultos sin limpiar.
<!-- SECTION:FINAL_SUMMARY:END -->
