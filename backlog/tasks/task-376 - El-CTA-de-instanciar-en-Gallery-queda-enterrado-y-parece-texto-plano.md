---
id: TASK-376
title: El CTA de instanciar en Gallery queda enterrado y parece texto plano
status: Done
assignee: []
created_date: '2026-12-24T22:15:56Z'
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
ordinal: 376000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-auditoria UX final (punto 9): Propose instantiation esta al final de una preview larguisima en el dock (hay que hacer scroll interno) y es un boton de 119x18px que en captura parece texto plano. Hay que subir la accion principal de la preview arriba (junto al titulo/estado ready), darle estilo de boton primario reconocible del sistema, y mantenerla solo donde TASK-375 la habilita (example-scene con preview ready). Las clases sin soporte siguen declarando su limite sin boton.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Al abrir la preview de composition-lab, la accion de proponer instanciar es visible sin scroll interno
- [x] #2 La accion se lee como boton primario (tamano y estilo del sistema), no como texto
<!-- AC:END -->
