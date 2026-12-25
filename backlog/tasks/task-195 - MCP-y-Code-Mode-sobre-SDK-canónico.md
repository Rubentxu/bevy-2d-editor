---
id: TASK-195
title: MCP y Code Mode sobre SDK canónico
status: Done
assignee: []
created_date: '2026-12-23T17:11:12Z'
updated_date: '2026-12-25T09:19:26Z'
labels:
  - agent-first
  - r2
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-189
  - TASK-192
  - TASK-193
  - TASK-194
priority: high
type: task
ordinal: 195000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar descubrimiento y esquemas del catálogo; eliminar listas divergentes; ejecutar el mismo SDK dentro de OpenSandbox.

Anclajes: editor-mcp-server.rs; editor-code-mode.rs; frontend/src/sdk.

Sucesora propuesta de TASK-176 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: editor-mcp-server.rs; editor-code-mode.rs; frontend/src/sdk.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B09 de bevy2d-agent-first-r2.zip (proposals/B09.md, intake.json). La clave B09 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Todas las capacidades aplicables invocables directamente o por composición; permisos explícitos; programa idéntico fuera/dentro del sandbox; medir llamadas, bytes y tokens reales si disponibles.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
MCP y Code Mode derivados del catalogo B01: las ops aplicables declaran superficies [Gui,Cli,Sdk,Mcp,CodeMode] en inventory.rs y derived_mcp_tools()/derived_codemode_tools() generan tools/list y la allowlist sin listas duplicadas (9 nativas conservan handler; el resto ejecuta via scene_cli::execute en-proceso con sobres/codigos identicos); Code Mode confina ademas logical_path/from_path en el puente. Excepciones declaradas en pasaporte: scene.open (documento completo; composicion con scene.get/inspect+entity.get), editor-sdk.runtime-session y persistent-transport (son el transporte). Permisos explicitos: cada tool declara efecto/permiso del pasaporte + anotaciones MCP, discover/describe los exponen, --read-only rechaza no-read con permission_denied antes de ejecutar, --project-dir sigue siendo la raiz autorizada. Mismo programa TS (mcp-codemode-roundtrip: entity.create B06 + logic.* B07 + validacion) ejecutado fuera por MCP directo y dentro de OpenSandbox via --bundle-dir: ROUNDTRIP PASS en ambos (12 llamadas; bytes 5360 en ambos modos por el mismo metodo; duracion programa 44ms fuera vs 345ms dentro; tokens NOT_RUN sin LLM, bytes como proxy etiquetado). Evidencia: mcp_stdio PASS 5/5 reejecutado por el supervisor con bld (surface derivada re-derivada desde pasaportes, ops B06/B07 por MCP real, read-only), suite code_mode ignorada 11/11 del worker en su OpenSandbox local, sin regresion en scene/authoring/logic/lenses/sdk_persistent ni editor-protocol. Commit d185a99 en main local, sin push. LIMITES: asset.open/logic.open devuelven cuerpos completos (paridad CLI); kits fuera de MCP por no estar en catalogo; runtime B08 solo en transporte persistente.
<!-- SECTION:FINAL_SUMMARY:END -->
