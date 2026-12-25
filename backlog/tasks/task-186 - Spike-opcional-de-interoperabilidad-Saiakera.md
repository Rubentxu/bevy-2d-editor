---
id: TASK-186
title: Spike opcional de interoperabilidad Saiakera
status: Done
assignee: []
created_date: '2026-12-23T14:41:35Z'
updated_date: '2026-12-25T09:19:31Z'
labels:
  - agent-first
  - delivery:optional-optimization
  - area:rust
  - clase:spike
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-174
priority: low
type: spike
ordinal: 186000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Probar intercambio de una escena o animación con formato existente; no fusionar motores ni extraer framework prematuro.
Anclajes: editor-model; editor-protocol.
Reconciliar antes de crear: TASK-37. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A16 de bevy2d-agent-first-backlog.zip (proposals/A16.md, intake.json). La clave A16 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ejemplo reproducible o decisión negativa con evidencia; sin dependencia obligatoria entre proyectos.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Spike de interoperabilidad con veredicto: VIABLE CONDICIONADO como sonda unidireccional de layout, NO integrar ahora. Saiakera (repo local, binario release 0.1.0 sin publicar, sin binario en PATH) expone schemas JSON v1 por familia; se eligio modules Assembly v1 por cercano a escena. Intercambio real probado y reejecutado por el supervisor: las 4 instancias de platformer-minimal convertidas a modules validadas por el binario Saiakera (schema saiakera.modulos.v1, counts.instances=4, measurement.passed=true, conversion determinista byte-identica). Se conserva identidad de instancia y layout XY; se pierde componentes/valores, overrides, animation_clips, rotacion y semantica de jerarquia (tabla campo a campo en docs/spikes/task186-saiakera-interoperability.md). Sentido inverso y MCP de Saiakera NOT_RUN. Coste estimado de adopcion: unidireccional robusto 1-2 semanas-persona siguiendo lossy; bidireccional sin perdidas inviable sin extender formatos. Cero dependencia obligatoria: 4 ficheros nuevos de ejemplo/spike, ninguna linea de produccion tocada. Commit 9380803 en main local, sin push.
<!-- SECTION:FINAL_SUMMARY:END -->
