---
id: TASK-159
title: >-
  SPIKE: actuator.translate utilizable (drag humano de conexiones + semantica
  Vec2)
status: Done
assignee: []
created_date: '2026-12-16T16:03:13Z'
updated_date: '2026-12-25T09:19:08Z'
labels:
  - spike
  - logic
  - area:rust
  - clase:spike
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: spike
ordinal: 159000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: SS5.13 (goldfish EXPERIMENTO). actuator.translate exige un Vec2 que ningun sensor produce y la GUI muestra 'This node type has no editable fields' (F-10); ademas el drag sintetico de conexiones fallo 0 aristas en 2 intentos (pendiente de humano). Spike: (1) probar drag de conexiones con entrada humana real o equivalente fiable; (2) definir de donde sale el Vec2 (campos editables en el nodo o sensor adecuado); (3) prototipo que mueva una entidad con translate en Play. Salida: decision viable/no viable con evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Evidencia de drag de conexiones (humano o equivalente) creando una arista
- [ ] #2 Decision documentada sobre campos Vec2 del nodo o sensor necesario
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Spike cerrado con decision en examples/demo-plataformas/feedback/spike-translate-task159.md (integrado a0c6ccf). Decision: actuator.translate = posicion absoluta destino asignada una vez por evaluacion disparada (lo que ya hace el consumidor Play, actuator_bus.rs:102). Puerto vector:Vec2 -> trigger:Action; Vec2 derivado en submit desde campos escalares x/y del nodo gateados por trigger (patron apply_impulse/set_animation), sin sensor Vec2 nuevo ni kind Vec2 en frontend. Drag humano: ruta actual sin cambios (paleta -> arrastre de handle -> onConnect/ConnectPorts); hipotesis F-10 '0 aristas' refutada como bloqueo: specs TASK-67/73/81 arrastran handles reales y estan en el gate PipelineK. Evidencia: PoC caracterizacion 4/4 verde bajo bld rust (desconectado hoy emite Vec2{0,0} ignorando field_values; always->translate valida rojo pero emite Bool inutil); paridad 6 tests verde. Honestidad: sin humano real ni e2e fresco en el spike (AC1 apoyado en specs CI existentes, declarado); divergencia Edit->Velocity inferida en codigo, no ejecutada. Derivadas creadas: TASK-163 (nucleo Rust+campos GUI x/y), TASK-164 (paridad Edit a Transform), TASK-165 (spec de drag fresco contra el nuevo handle, depende de 163). D-T5 labels en handles: opcional, no creada. D-T6 productor de teclado en Play: ya es alcance de TASK-147.
<!-- SECTION:NOTES:END -->
