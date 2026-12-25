---
id: TASK-382
title: Podar diagnosticos sprite_image_not_found de assets ya no referenciados
status: Done
assignee: []
created_date: '2026-12-24T22:34:07Z'
updated_date: '2026-12-25T09:19:55Z'
labels:
  - ux
  - area:frontend
  - clase:enhancement
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: enhancement
ordinal: 382000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo fuera de alcance de TASK-379, observado en su sonda: el diagnostico sprite_image_not_found persiste en Problems aunque el asset erroneo se vacie o se sustituya por otro valido. Los diagnosticos del preview (crates/editor-bevy/src/preview_runtime.rs:236 aprox) nunca se podan para assets que ya no estan referenciados por ningun Sprite2D del documento, asi que Problems puede mostrar un error fantasma sobre una imagen que ya no se usa. Hay que podar/reconciliar esos diagnosticos contra las referencias vivas del documento en cada refresco de validacion, conservando el aviso cuando el asset sigue referenciado pero ausente.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Con el asset erroneo vaciado o sustituido, sprite_image_not_found desaparece de Problems
- [x] #2 Con el asset erroneo aun referenciado, el diagnostico sigue presente
<!-- AC:END -->
