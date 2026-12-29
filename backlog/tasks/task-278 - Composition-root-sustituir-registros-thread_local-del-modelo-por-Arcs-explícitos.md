---
id: TASK-278
title: >-
  Composition root: sustituir registros thread_local del modelo por Arcs
  explícitos
status: Done
assignee: []
created_date: '2026-12-24T15:43:07Z'
updated_date: '2026-12-25T09:19:34Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies: []
references:
  - docs/audit-2026-12-architecture.md
priority: high
type: task
ordinal: 278000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo Alta 4: 7 registros globales thread_local en editor-model/src/ports.rs:119,156,257,337,453,513,610,717 (store, sesión, rig, selección, changeset, extensiones, importadores, schemas). Estado ambiental con orden de registro implícito (connascence de ejecución/timing/identidad): todo el grafo depende de que alguien registró antes. Introducir un composition root que pasa Arcs explícitos a los servicios; las celdas thread_local quedan solo en el borde WASM tras un único contenedor si hacen falta.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los servicios del modelo reciben sus dependencias por constructor (Arc) y no consultan registros thread_local en rutas de producción
- [x] #2 Los tests focales de editor-model/editor-application afectados pasan sin registro global previo
<!-- AC:END -->
