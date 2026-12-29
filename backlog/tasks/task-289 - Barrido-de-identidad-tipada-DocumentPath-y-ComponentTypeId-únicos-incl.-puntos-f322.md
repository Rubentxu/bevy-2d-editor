---
id: TASK-289
title: >-
  Barrido de identidad tipada: DocumentPath y ComponentTypeId únicos (incl.
  puntos [f32;2])
status: Done
assignee: []
created_date: '2026-12-24T15:44:39Z'
updated_date: '2026-12-25T09:19:35Z'
labels:
  - audit-2026-12
  - architecture
  - area:architecture
  - clase:task
  - oleada:audit-2026-12
  - sin-hito
dependencies:
  - TASK-282
references:
  - docs/audit-2026-12-architecture.md
priority: medium
type: task
ordinal: 289000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgos Media 9 y Baja 14: identidad stringly-typed pese a existir newtypes — rutas de sesión como &str (editor-model/src/session_port.rs:39,57,60,63) y type_id: String en componentes (component.rs:9) mientras ComponentTypeId se usa en schema.rs:50 y scene_instance.rs:33; mezclarlos compila (connascence de identidad/tipo). Puntos posicionales [f32; 2] omnipresentes (capabilities.rs:39,64,80,113; world.rs:102) pese a los tipos *Point/*Space de composition. Barrido guiado por el compilador a DocumentPath y ComponentTypeId únicos, y reutilizar el newtype de punto del modelo en protocol/application.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las rutas de sesión y los type_id de componentes usan los newtypes únicos en todo el workspace (sin &str/String equivalentes en esas rutas)
- [x] #2 Los puntos 2D cruzan las fronteras como newtype tipado, no como [f32; 2]; focales afectados en verde
<!-- AC:END -->
