---
id: TASK-374
title: Declarar superficie Gui de playtest en el inventario tras el puente 369
status: Done
assignee: []
created_date: '2026-12-24T21:22:40Z'
updated_date: '2026-12-25T09:19:54Z'
labels:
  - ux
  - area:frontend
  - clase:feature
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: feature
ordinal: 374000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
TASK-369 porto verify/inspect/diagnose al navegador (exports playground_playtest_* en editor-wasm, gateway verify/inspect/diagnosePlaygroundReplay, visor real en PlaygroundPanel) pero no toco el inventario de protocolo por WIP ajeno en capabilities.json/inventory.rs. Las entradas editor-playtest.* siguen declarando CLI_SDK_MCP_CODEMODE sin Gui, en contradiccion con la superficie real ya entregada. Hay que voltearlas a Gui+CLI+SDK+MCP+CodeMode (o la combinacion exacta que el patron de 351 uso para rig.*), regenerar capabilities.json y la matriz de paridad con sus generadores, y verificar capability_inventory en verde. Limites a declarar en la propia entrada si el inventario los admite: verificacion en navegador contra el mundo Lab; playback contra documento de usuario sigue nativo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las entradas playtest.* declaran la superficie Gui real y el golden regenerado coincide
- [x] #2 capability_inventory y paridad en verde; ningun otro contador cambia sin causa
<!-- AC:END -->
