---
id: TASK-185
title: Entrega agéntica completa y matriz de paridad
status: Done
assignee: []
created_date: '2026-12-23T14:41:25Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-177
  - TASK-178
  - TASK-179
  - TASK-180
  - TASK-182
  - TASK-183
  - TASK-184
priority: high
type: task
ordinal: 185000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Agente externo crea, modifica, simula, diagnostica, renderiza y exporta juego; documentar instalación y ejemplos ejecutables.
Anclajes: examples/demo-plataformas; CLI; SDK; MCP; WebMCP.
Reconciliar antes de crear: TASK-99, TASK-144..146, TASK-61, TASK-64. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A15 de bevy2d-agent-first-backlog.zip (proposals/A15.md, intake.json). La clave A15 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejecutar desde checkout limpio con artefactos reales; matriz de capacidades públicas sin huecos no declarados; GUI smoke y exportación compilada; revisión independiente.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Entrega agentica completa: jornada e2e ejecutable desde checkout limpio (git archive a temporal, ya borrado; CARGO_TARGET_DIR compartido y TSC declarados) con artefactos reales construidos con bld — SUMMARY pass=9 fail=0 not_run=1 dentro de la jornada: build, discover por CLI (75 entradas) y por MCP stdio real (9 tools, total=75), crear demo con kit TASK-182 (16 asserts), modificar con Code Mode TASK-177 (rename verificado en bytes con revisiones encadenadas), simular+asertar (platformer_scenario 2 + headless 4), diagnosticar causal TASK-178 (5, receipt stale rechazado), render offscreen PNG real, export compilada TASK-61 (scene.rs compila y coincide; export_character fuera de esta corrida). GUI smoke NOT_RUN dentro del checkout limpio (sin node_modules, coste declarado) y ejecutado aparte por el worker desde el arbol principal: capabilities-smoke PASS 21 passed. Matriz de paridad generada por script reejecutable desde capabilities.json (75 capacidades x 6 superficies; el generador falla si una celda no-available carece de motivo: sin huecos no declarados) y REGENERADA por el supervisor con md5 identico y sin diff; conteos corroborados (available GUI 17/CLI 10/SDK 10/MCP 14/WebMCP 8/CodeMode 13; inventario 33 available/18 ui-only/24 not-implemented). Documentacion en docs/agentic-delivery.md con comandos exactos de reproduccion. Commit 2ff6557 en main local, sin push; ningun servidor sobrevivio a la jornada. LIMITES: checkout limpio necesita npm ci (red) o TSC externo para el kit; render exige wgpu; WebMCP real y aislamiento de red de Code Mode siguen NOT_RUN (TASK-180/177).
<!-- SECTION:FINAL_SUMMARY:END -->
