---
id: TASK-149
title: >-
  SPIKE: semantica de matching para sensores posicionales
  (collision/proximity/target_tag)
status: Done
assignee: []
created_date: '2026-12-16T16:02:01Z'
updated_date: '2026-12-25T09:19:08Z'
labels:
  - spike
  - logic
  - gameplay
  - area:rust
  - clase:spike
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: spike
ordinal: 149000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: P3 del informe clasificado EXPERIMENTO por goldfish. sensor.collision siempre 0 y sensor.proximity devuelve constante (confirmado literal en codigo, sin rama por modo); la receta compara 2.0 < 2.0. Antes de implementar: definir matching por target_tag (la escena no tiene tags hoy), que sensor/propiedad usa cada nodo, coste de deteccion por frame en preview, y compatibilidad con recetas builtin existentes. Salida: decision documentada + prototipo minimo si procede; NO implementar completo en esta tarea.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Documento de decision con semantica de matching, coste y compatibilidad
- [ ] #2 Prototipo o spike ejecutable que detecte proximidad/colision en la demo, o evidencia de por que no
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Spike cerrado con decision en examples/demo-plataformas/feedback/spike-sensores-task149.md (commit f27b780, ya en main). Decision falsable: collision=Float(1.0) si AABB solapa (bordes inclusivos) algun objetivo emparejado, 0.0 sin snapshot; proximity=gap borde-a-borde (0 tocando, f32::MAX sin objetivo), distance obsoleto; target_tag = nombre efectivo (editor.Name o Entity.name como Name Bevy al spawnear), ASCII case-insensitive+trim, dueno excluido, vacio fail-closed. Productor Bevy edge-triggered (Play+Edit) con snapshot Resource por (entity_bits,node_id) y SensorEvent solo en flanco 0->1. Evidencia: stubs en logic_evaluator.rs:937/:1003, trait sin contexto logic_registry.rs:84, despacho dirty-only logic_dispatch.rs:92; T18/T19 fijan el stub actual (2 passed); PoC /tmp/ux-fix-149/poc_sensors.py 17/17 PASS contra escena real. Hallazgos extra: la GUI no puede escribir target_tag (logicNodeFields.ts), el nombre no llega al mundo Bevy, emit_signal/modify_health sin consumidor en Play. Derivadas: TASK-161 (productor+snapshot+evaluadores+fallback Name+campo GUI+binding Coin) y TASK-162 (gate de trigger en modify_health). D4 (consumidor emit_signal) queda anotado sin tarea: falta decision de semantica observable. D6 editor.Tags queda como fase 2 opcional descartada para este alcance.
<!-- SECTION:NOTES:END -->
