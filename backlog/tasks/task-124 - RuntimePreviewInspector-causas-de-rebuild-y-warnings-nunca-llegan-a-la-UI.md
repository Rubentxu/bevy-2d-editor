---
id: TASK-124
title: 'RuntimePreviewInspector: causas de rebuild y warnings nunca llegan a la UI'
status: Done
assignee: []
created_date: '2026-12-15T20:54:23Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 124000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo de TASK-123 probado en la app viva: (1) el productor Rust registra causas (record_rebuild_cause en preview_runtime process_commands) y existe el export get_rebuild_cause_wasm, pero frontend/src/engine-bridge.ts nunca lo asigna a window; el hook de RuntimePreviewInspector sondea window.get_rebuild_cause_wasm (undefined) y la seccion .rpi-rebuild-cause nunca renderiza en produccion. Fix: asignar el export en engine-bridge.ts como los demas puentes. (2) PreviewMetrics (get_preview_metrics_wasm) solo serializa fps, frame_time_ms y rebuild_count: no existe campo warnings, asi que .rpi-warnings nunca puede renderizar; hace falta campo productor + sitio de poblacion (p. ej. warning de sprite con asset ausente). Al aterrizar ambos: los Branch B de TASK-123 (inyeccion por seam, divulgada en comentarios) deben pasar a disparadores reales por UI.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras un rebuild real en Play, .rpi-rebuild-cause es visible con su causa sin inyeccion de seams
- [x] #2 Una condicion de warning real (sprite con asset ausente) muestra .rpi-warnings con el texto
- [x] #3 runtime-preview-v2 Branch B sustituido por disparadores reales; spec verde 2x sin sobrescribir window.*_wasm
<!-- AC:END -->

## Cierre (2026-12-15)

Dos huecos cerrados: engine-bridge.ts asigna get_rebuild_cause_wasm (y su hermano get_logic_activation_events_wasm) a window siguiendo el patron existente; PreviewMetrics gana warnings: Vec<String> poblado desde los diagnosticos SpriteImageDiagnostic en cada rebuild. runtime-preview-v2 9/9 x2 con datos reales; cargo test -p editor-bevy 782 passed (3 tests nuevos de contrato).

Evidencia: corrida PipelineK completa local SUCCESS sobre `5549200` (run `51c306b1-3d07-43c5-8fef-91c1a03291c7`, FULL_EXIT=0) tras dos intentos fallidos solo por contencion de otra sesion en esta maquina compartida (runs sellados ajenos; cada config afectada verde en aislamiento). Integracion por cherry-pick desde las ramas de worker; el codigo llego a origin/main con los pushes de backlog en la misma cadena y el gate verde lo valida sobre la revision exacta pusheada.
