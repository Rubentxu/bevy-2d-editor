---
id: TASK-371
title: Picker visual de generadores en PlaygroundPanel consumiendo el puente 368
status: Done
assignee: []
created_date: '2026-12-24T20:42:59Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 371000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-352/368. El puente ya existe: list_generators/describe_generator sobre GraphicPlaygroundSession (playground_graphic.rs:567), exports playground_generators_list/describe en playground_bridge.rs:154 y gateway listPlaygroundGenerators/describePlaygroundGenerator en EditorGateway.ts:1056, con test nativo y gateway-contract en verde. Falta solo el consumo visual: selector en el paso de generacion poblado desde la lista real (sin teclear id), descripcion/parameters_schema al elegir (el core NO tiene texto legible: etiquetar con id y mostrar parametros del schema), y retirar pg-generator-hint de TASK-352 al estado real. Ojo: el paquete wasm servido en dev puede no incluir los exports nuevos hasta regenerarlo (wasm-pack fallo en su post-paso en la sesion 368): verificar en vivo y regenerar o declarar el limite exacto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El paso de generacion lista generadores reales sin teclear el id
- [x] #2 Al elegir se ven sus parametros del schema y el flujo llega a not_run tipado en wasm como hoy
<!-- AC:END -->
