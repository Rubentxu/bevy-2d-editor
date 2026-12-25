---
id: TASK-180
title: WebMCP y paridad de sesión gráfica
status: Done
assignee: []
created_date: '2026-12-23T14:40:38Z'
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
priority: medium
type: task
ordinal: 180000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Adaptador con detección de soporte; contexto de documento y selección; misma autorización y dispatcher; fallback SDK.
Anclajes: frontend/src/services/EditorGateway.ts; engine-bridge.ts.
Reconciliar antes de crear: TASK-19, TASK-45, TASK-157. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A10 de bevy2d-agent-first-backlog.zip (proposals/A10.md, intake.json). La clave A10 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cliente compatible descubre y modifica documento abierto; cambio visible y undo coherente; navegador incompatible conserva GUI.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Adaptador WebMCP en frontend (webmcp-adapter.ts) cableado en App.tsx: deteccion tolerante de navigator.modelContext.registerTool; con soporte registra 7 tools con paridad TASK-176 (discover/describe/inspect/scene.get/scene.rename_entity/scene.set_component_field/scene.undo) ejecutadas por el mismo gateway.dispatchCommand y bridge.undo de la sesion grafica (mismo documento abierto, mismo historial undo, contexto de seleccion vivo), respuestas acotadas y errores con codigos semanticos TASK-176. Sin soporte: register() no lanza, cero registros, GUI intacta y fallback al SDK TASK-174. Evidencia reejecutada por el supervisor: prueba node headless PASS 44 asserts (unsupported sin registros; discover/describe/inspect; rename y set-field observables en el documento de sesion; undo de ambas; errores invalid_input/not_found) mas tsc --noEmit del proyecto exit 0 y eslint/prettier limpios (worker). Commit 65b0d49 en main local, sin push. LIMITES: cliente WebMCP real en navegador compatible NOT_RUN (sin modelContext ni navegadores en el entorno; cliente simulado con fake modelContext y bridge WASM en memoria con semantica fiel para estas operaciones); scene.create/save/list quedan en stdio/SDK por no tener analogo en el documento abierto.
<!-- SECTION:FINAL_SUMMARY:END -->
