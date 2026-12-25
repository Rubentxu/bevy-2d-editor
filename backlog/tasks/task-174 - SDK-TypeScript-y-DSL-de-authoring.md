---
id: TASK-174
title: SDK TypeScript y DSL de authoring
status: Done
assignee: []
created_date: '2026-12-23T14:39:44Z'
updated_date: '2026-12-25T09:19:24Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-172
priority: high
type: task
ordinal: 174000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Derivar tipos TS del contrato; builders composables, comandos agrupados, errores discriminados; SDK Rust mediante API pública existente.
Anclajes: editor-protocol; frontend/src/services/scene-api.ts.
Reconciliar antes de crear: TASK-15..19, TASK-61. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A04 de bevy2d-agent-first-backlog.zip (proposals/A04.md, intake.json). La clave A04 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Programa TS crea escena con entidades y assets, guarda y reabre; prueba de compatibilidad y tipos; sin parser nuevo.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
SDK TypeScript minimo en frontend/src/sdk/ (unico paquete TS del repo): tipos derivados de los DTOs Rust de editor-model/editor-protocol con fuente documentada por tipo, builders composables con batch (scene/entity/instance/asset), errores discriminados SdkError espejo del contrato CLI TASK-172 y transporte Node por spawn del binario editor-scene-cli sin re-exportar Node al bundle de navegador; solo operaciones available del inventario TASK-171. Evidencia reejecutada por el supervisor: tsc --noEmit del SDK y de la config raiz PASS, y programa authoring-roundtrip (crea escena con 2 entidades y asset por SDK, guarda con revision, reabre por CLI TASK-172 y verifica contenido mas not_found y revision_conflict) ROUNDTRIP PASS 15 asserts exit 0. Commit 976c610 en main local, sin push, sin dependencias nuevas instaladas. Limites: el CLI persiste documentos de escena; los ficheros de asset en el store quedan para la app host; el binario se resuelve por EDITOR_SCENE_CLI/CARGO_TARGET_DIR.
<!-- SECTION:FINAL_SUMMARY:END -->
