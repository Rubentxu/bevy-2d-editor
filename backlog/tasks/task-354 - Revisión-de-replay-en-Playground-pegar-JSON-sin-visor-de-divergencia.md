---
id: TASK-354
title: 'Revisión de replay en Playground: pegar JSON sin visor de divergencia'
status: Done
assignee: []
created_date: '2026-12-24T19:33:39Z'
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
ordinal: 354000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
playtest.verify/inspect/propose_correction no tienen superficie Gui (inventory.rs:1268); la GUI solo ofrece pegar el replay JSON en un textarea (PlaygroundPanel.tsx:330) sin selector de replay ni lectura de la primera divergencia. El diagnóstico actual sugiere ajustar la posición de una entidad por nombre (ambigüedad con nombres repetidos) sin separar síntoma de causa. Hay que dar selector de replay cuando el bridge lo permita, mostrar hechos (primera divergencia por id estable) separados de hipótesis, y retirar la corrección por nombre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El usuario elige un replay sin pegar JSON a mano cuando existe fuente de replays en el proyecto
- [ ] #2 La primera divergencia se muestra por identidad estable con sus valores, separada de cualquier hipótesis
<!-- AC:END -->
