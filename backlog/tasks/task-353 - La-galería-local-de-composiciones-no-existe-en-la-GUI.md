---
id: TASK-353
title: La galería local de composiciones no existe en la GUI
status: Done
assignee: []
created_date: '2026-12-24T19:33:28Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 353000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
gallery.list/describe/preview/instantiate/remix (5 capacidades) solo están en CLI/SDK/MCP/CodeMode (inventory.rs:1051) y hay cero aciertos gallery en frontend/src/components|services: el usuario no puede explorar ni instanciar la galería local desde la interfaz. Verificar si hay puente WASM para gallery; si lo hay, añadir un panel mínimo coherente con el dock (lista, preview, instanciar) reutilizando componentes; si no lo hay, registrar el hueco de puente con evidencia en vez de simular datos.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Desde la GUI se puede listar la galería y abrir la preview de una entrada real
- [ ] #2 Instanciar una entrada desde la GUI propone el ChangeSet por el flujo de aprobación existente, nunca aplica directo
<!-- AC:END -->
