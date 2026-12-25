---
id: TASK-352
title: Playground obliga a teclear el generator_id a mano
status: Done
assignee: []
created_date: '2026-12-24T19:33:17Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 352000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
generator.list y generator.describe solo existen en CLI/SDK/MCP/CodeMode (inventory.rs:793); en la GUI la única huella es un input de texto libre con default gen.platformer.fragment (PlaygroundPanel.tsx:57 y :293). El usuario debe conocer el id exacto y los parámetros sin ayuda. Hay que poblar el selector desde generator.list vía el puente disponible (o registrar su ausencia exacta), mostrar la descripción y los parámetros al elegir, y mantener el valor tecleado como escape avanzado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El Playground lista los generadores disponibles sin teclear ningún id
- [ ] #2 Al elegir un generador se muestran su descripción y parámetros editables
<!-- AC:END -->
