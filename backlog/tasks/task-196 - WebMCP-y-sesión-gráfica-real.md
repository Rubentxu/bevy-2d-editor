---
id: TASK-196
title: WebMCP y sesión gráfica real
status: Done
assignee: []
created_date: '2026-12-23T17:11:21Z'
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
  - TASK-192
  - TASK-193
  - TASK-194
priority: high
type: task
ordinal: 196000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Derivar contratos comunes y usar dispatcher real; gestionar contexto, permisos y ciclo de registro.

Anclajes: frontend/src/services/webmcp-adapter.ts.

Sucesora propuesta de TASK-180 (no reabre la tarea Done; la evoluciona).
Referencias de la propuesta: frontend/src/services/webmcp-adapter.ts.
No objetivos: No reabrir Done ni duplicar lógica o tracker. No ampliar alcance sin autorización.

Integración (2026-12-23): propuesta B10 de bevy2d-agent-first-r2.zip (proposals/B10.md, intake.json). La clave B10 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Navegador compatible real descubre e invoca operaciones; cambios visibles y undo coherente; fallback GUI en navegador incompatible; no aprobar con fake exclusivamente.
- [x] #2 Evidencia primaria atribuida a commit, artefacto, comando, resultado y límites; supervisor verifica destino y criterios pendientes.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
WebMCP real verificado en esta maquina: Chromium 151 (Chrome for Testing 151.0.7922.34) expone navigator.modelContext.registerTool solo en contexto seguro con --enable-features=WebMCP (sonda de 9 rondas: 160/161 mueven la API a document.modelContext; la baja correcta es registerTool(tool,{signal}) como segundo argumento — el diseno TASK-180 de abort() sobre el retorno NO desregistraba nada en Chrome real). Las 17 tools se derivan de los pasaportes B01 (pasaporte edit.undo -> scene.undo; vocabulario MCP entity.*/component.*) via golden -> scripts/generate-webmcp-catalog.py -> webmcp-catalog.ts, ejecutadas por el dispatcher real EditorGateway+bridge.undo con ciclo register/dispose por AbortSignal y rollback a GUI sin lanzar; excepciones declaradas (scene.create/save/list filesystem, instance/asset bridges, logic/anim bridges propios, lentes). Evidencia reejecutada por el supervisor: spec webmcp-real-session PASS 2/2 en Chromium 151 real (--enable-webmcp-testing: toolsAdded via CDP -> invokeTool inspect + entity.rename visible en jerarquia + undo restaura; sin flags: GUI funcional sin modelContext), puertos libres y sin procesos residuales; suite node 102 asserts y pin Rust de derivacion del worker en verde. Commit 2944b79 en main local, sin push. LIMITES: invokeTool CDP exige --enable-webmcp-testing; 160/161 cubiertos en deteccion/ suite node pero no re-ejecutados contra la app; el spec fija la ruta del binario 151 en esta maquina.
<!-- SECTION:FINAL_SUMMARY:END -->
