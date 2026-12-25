---
id: TASK-369
title: >-
  Puente de replay para el navegador: portar el nucleo o verificar sin bevy
  nativo
status: Done
assignee: []
created_date: '2026-12-24T20:36:06Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 369000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-354. Medido en vivo: playtest_verify/inspect/propose_correction son undefined en el navegador porque crate::playtest esta cfg(not(wasm32)) en editor-application lib.rs:23 (depende de gameplay-runtime/bevy nativos) y el paso playtest de la lane grafica devuelve NotRun tipado en wasm32 (playground_graphic.rs:820). El inventario declara las tres superficies CLI_SDK_MCP_CODEMODE sin Gui. Entrega: portar el nucleo minimo de replay/verify a wasm32 o un subconjunto verificable sin bevy nativo, export wasm_bindgen junto a playground_bridge, y que el visor ya preparado en PlaygroundPanel (hechos pg-step-divergence-* por StableId, hipotesis pg-step-hypotheses-*, correccion pg-step-correction-*) consuma datos reales. Ojo: first_difference del runtime identifica por nombre (replay.rs:473); la identity por StableId debe salir de diagnose_divergence, no del nombre. Si el port completo no cabe, entregar el subconjunto verificable con su limite declarado fila a fila.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Desde el navegador se verifica un replay real y la primera divergencia llega por StableId
- [x] #2 El visor del Playground muestra hechos e hipotesis con datos del puente, sin stubs
<!-- AC:END -->
