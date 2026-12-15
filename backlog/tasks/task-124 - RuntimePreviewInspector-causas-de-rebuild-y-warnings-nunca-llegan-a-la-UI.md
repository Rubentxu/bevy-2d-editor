---
id: TASK-124
title: 'RuntimePreviewInspector: causas de rebuild y warnings nunca llegan a la UI'
status: In Progress
assignee: []
created_date: '2026-12-15T20:54:23Z'
labels:
  - ux
  - gui
  - tests
dependencies: []
priority: medium
ordinal: 124000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-123 probado en la app viva: (1) el productor Rust registra causas (record_rebuild_cause en preview_runtime process_commands) y existe el export get_rebuild_cause_wasm, pero frontend/src/engine-bridge.ts nunca lo asigna a window; el hook de RuntimePreviewInspector sondea window.get_rebuild_cause_wasm (undefined) y la seccion .rpi-rebuild-cause nunca renderiza en produccion. Fix: asignar el export en engine-bridge.ts como los demas puentes. (2) PreviewMetrics (get_preview_metrics_wasm) solo serializa fps, frame_time_ms y rebuild_count: no existe campo warnings, asi que .rpi-warnings nunca puede renderizar; hace falta campo productor + sitio de poblacion (p. ej. warning de sprite con asset ausente). Al aterrizar ambos: los Branch B de TASK-123 (inyeccion por seam, divulgada en comentarios) deben pasar a disparadores reales por UI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Tras un rebuild real en Play, .rpi-rebuild-cause es visible con su causa sin inyeccion de seams
- [ ] #2 Una condicion de warning real (sprite con asset ausente) muestra .rpi-warnings con el texto
- [ ] #3 runtime-preview-v2 Branch B sustituido por disparadores reales; spec verde 2x sin sobrescribir window.*_wasm
<!-- AC:END -->


## Estado (2026-12-15)

Entregada e integrada en main local (`a65ef60`): bridge get_rebuild_cause_wasm asignado a window en engine-bridge.ts y campo warnings real en PreviewMetrics poblado desde diagnosticos de Sprite2D; Branch B de TASK-123 sustituidos por disparadores reales (9/9 x2 en el worker). Pendiente: verde de la corrida PipelineK en curso y push; el cierre se marca entonces.
