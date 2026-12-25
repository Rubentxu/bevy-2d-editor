---
id: TASK-194
title: SDK persistente y runtime programable
status: Done
assignee: []
created_date: '2026-12-23T17:11:04Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-190
  - TASK-191
priority: high
type: task
ordinal: 194000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Transporte persistente compatible con SDK; exponer run, step, input, inspect, export y cancelación.

Anclajes: frontend/src/sdk/cli-transport.ts; crates/editor-application/src/bin/editor-mcp-server.rs.

Sucesora propuesta de TASK-174 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/sdk/cli-transport.ts; crates/editor-application/src/bin/editor-mcp-server.rs.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B08 de bevy2d-agent-first-r2.zip (proposals/B08.md, intake.json). La clave B08 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo SDK con transporte corto y persistente; medir 100 operaciones equivalentes; runtime real y exportación compilada accesibles sin GUI.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Transporte persistente del SDK sin tocar el codigo del programa TS: despacho completo del CLI extraido a scene_cli::execute (binario como wrapper fino, mismas salidas/codigos por construccion) y servidor nuevo editor-sdk-server (lineas JSON stdio, hilo lector + ejecutor secuencial, EOF/session.close -> exit 0) que ejecuta ese despacho en-proceso y expone sesiones de runtime sobre el stack compartido B04 (runtime.launch/step/run/input/inspect/cancel/close/export con cancelacion real via AtomicBool entre ticks) y exportacion TASK-61 verificada por relectura+hash. persistent-transport.ts implementa la misma interfaz CliTransport (timeout 30s, dispose elegante con SIGKILL de respaldo). Medicion 100 ops equivalentes (40 create + 30 get + 20 set-field + 10 getScene, proyectos frescos, warmup excluido): corto 818.2ms vs persistente 391.8ms con resultados identicos 100/100 (worker; sdk_persistent_server PASS 1/1 reejecutado por el supervisor con bld, incl. cancelacion de run de 10M ticks con sesion viva y export verificado; node persistent-roundtrip y benchmark ALL PASS sin huerfanos del worker). Commit 694afc2 en main local, sin push. LIMITES: el servidor reabre SceneService por operacion (la ganancia medida es eliminar spawn, ~2x en este lote, no afirmacion general); runtime.launch convierte entidades a SceneAssetDocument sintetico (instances colocadas no expandidas, mismo subconjunto que export); export verifica releyendo+hash, no recompilando; binario servidor ~368MB debug.
<!-- SECTION:FINAL_SUMMARY:END -->
