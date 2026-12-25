---
id: TASK-172
title: Proyecto nativo y CLI de escena
status: Done
assignee: []
created_date: '2026-12-23T14:39:25Z'
updated_date: '2026-12-25T09:19:24Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-171
priority: high
type: task
ordinal: 172000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reutilizar ProjectStore con adaptador filesystem y sesión nativa; CLI Clap con JSON, códigos de salida y modo no interactivo.
Anclajes: editor-application/src/ports/project_store.rs; editor-storage-web.
Reconciliar antes de crear: TASK-8, TASK-37, TASK-40. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A02 de bevy2d-agent-first-backlog.zip (proposals/A02.md, intake.json). La clave A02 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear, guardar, reabrir y consultar escena desde binario real; roundtrip con formato web; conflicto de revisión no pierde datos.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Adaptador filesystem de ProjectStore (escritura atomica tmp+rename, rutas confinadas a la raiz, revision = SHA-256 del contenido) y binario CLI Clap editor-scene-cli (create/save/open/get/list/capabilities) sobre EditorSession nativa: JSON en stdout, errores estructurados en stderr, exit codes 0/2/3/4/5/6 documentados en --help. Inventario TASK-171 ampliado con 6 capacidades editor-cli/* available, capabilities.json regenerado con el generador dorado. Evidencia: tests de integracion contra el binario real PASS 5/5 (roundtrip nativo-web en ambos sentidos contra editor-storage-web, conflicto de revision con exit 4 sin perder datos), editor-protocol PASS 4/4, archcheck PASS, todo con bld y reejecutado en focal por el supervisor. Commit c98d32f en main local, sin push. Limites declarados por el worker: save sin --expected-revision sobrescribe; atomicidad por fichero sin fsync; NOT_RUN workspace completo, build wasm32 del adaptador (cfg not wasm32) y roundtrip BSN (fuera del mecanismo minimo).
<!-- SECTION:FINAL_SUMMARY:END -->
