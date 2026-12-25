---
id: TASK-177
title: Code Mode aislado y composición
status: Done
assignee: []
created_date: '2026-12-23T14:40:11Z'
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
  - TASK-175
priority: high
type: task
ordinal: 177000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Evaluar OpenSandbox como proveedor; SDK TS con permisos mínimos, presupuesto y cancelación; sin secretos del host ni red por defecto.
Anclajes: editor-application; editor-protocol.
Reconciliar antes de crear: TASK-55. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A07 de bevy2d-agent-first-backlog.zip (proposals/A07.md, intake.json). La clave A07 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Programa compuesto crea y valida escena real; límites y denegaciones comprobados; medir llamadas, tokens y duración frente a MCP directo.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Code Mode en editor-application (binario editor-code-mode): el host copia el programa a un sandbox 0700, lanza Node con entorno depurado (env_clear, solo EDITOR_CODEMODE_SOCKET) y actua de puente Unix-socket hacia el MCP TASK-176 aplicando antes de reenviar: allowlist de tools, confinamiento de rutas al --project-dir, presupuesto de llamadas, timeout con SIGKILL al grupo de procesos y topes de salida. Programa compuesto de ejemplo: una ejecucion descubre, describe, crea, guarda con revision optimista e inspecciona una escena real (6 round-trips directos -> 1 ejecucion; payload 3238 bytes frente a 6708 JSON-RPC directo; duraciones con ambitos declarados en el test). OpenSandbox evaluado y NO adoptado en este incremento (sin binario/módulo/crate utilizable offline de forma focal; execd sin servidor de control). Evidencia reejecutada por el supervisor con bld: code_mode PASS 8/8 (denegaciones, secreto ausente, timeout mata arbol, topes cortan) mas inventario 4/4 y mcp 1/1 del worker. Commit e32a423 en main local, sin push. NOT_RUN declarados: aislamiento de red real (hijo mismo uid sin netns), tokens LLM (proxy en bytes), tick headless TASK-173 desde Code Mode.
<!-- SECTION:FINAL_SUMMARY:END -->
