---
id: TASK-368
title: Puente WASM generator.list/describe para que la GUI pueda ofrecer el picker
status: Done
assignee: []
created_date: '2026-12-24T20:30:10Z'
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
ordinal: 368000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-352. El core existe (list_generators/describe_generator en crates/editor-application/src/extension/generator.rs:1376) pero es inalcanzable desde el navegador: playground_bridge.rs solo exporta playground_snapshot_graphic y playground_run_graphic, lib.rs de editor-wasm no exporta generadores, GraphicPlaygroundSession.ensure_registry es privado y el snapshot no incluye ids ni descripciones; en wasm32 run_experiment para typed es not_run. Entrega: metodos publicos list/describe sobre la sesion grafica, dos exports wasm_bindgen junto a los puentes existentes, metodos en EditorGateway, test focal Rust del puente y consumo minimo en PlaygroundPanel reutilizando la ayuda de TASK-352 (pg-generator-hint se retira o pasa a estado real). Sin inventar: si algun generador no es describible en wasm, listarlo como no disponible con su causa.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde el navegador se listan los generadores reales y se describe el elegido
- [ ] #2 Test focal del puente en verde y consumo Playwright del selector sin ids tecleados
<!-- AC:END -->
