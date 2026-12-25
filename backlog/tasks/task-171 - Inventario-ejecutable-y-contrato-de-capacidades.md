---
id: TASK-171
title: Inventario ejecutable y contrato de capacidades
status: Done
assignee: []
created_date: '2026-12-23T14:39:06Z'
updated_date: '2026-12-25T09:19:24Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 171000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Enumerar capacidades funcionales y sus adaptadores; distinguir UI-only, disponible y no implementada. Derivar esquemas y versiones de una fuente canónica.
Anclajes: editor-protocol; editor-application; frontend/src/commands/catalog.ts.
Reconciliar antes de crear: TASK-15..19, TASK-45. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A01 de bevy2d-agent-first-backlog.zip (proposals/A01.md, intake.json). La clave A01 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Inventario generado cubre cada operación pública observada; una capacidad ausente falla explícitamente; contrato de escena probado sin navegador.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Inventario ejecutable de capacidades en editor-protocol (inventory.rs + capabilities.json versionado): 59 capacidades adjudicadas con evidencia (17 available via adaptador WASM/frontend, 18 ui-only, 24 not-implemented con adapter none); los 8 traits de protocolo no tienen implementacion hoy, la superficie real vive en editor-wasm/editor-bevy y handlers frontend. Test sin navegador (stub de traits con conteos por trait y dispatch available/not-implemented, cobertura de catalogos frontend y roundtrip serde de DTOs de escena) PASS 4/4 reejecutado por el supervisor con bld rust cargo test -p editor-protocol; fmt y clippy focalizados PASS; consumidores editor-application/editor-wasm compilan. Commit 43fe1fa en main local; push a origin consolidado pendiente de gate completo sobre las 58 commits adelantadas. Limites: available significa invocable via adaptador listado, no via trait; la reconciliacion frontend es manual (sin parser nuevo).
<!-- SECTION:FINAL_SUMMARY:END -->
