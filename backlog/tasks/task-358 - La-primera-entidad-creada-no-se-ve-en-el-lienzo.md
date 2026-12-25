---
id: TASK-358
title: La primera entidad creada no se ve en el lienzo
status: Done
assignee: []
created_date: '2026-12-24T19:38:24Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 358000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: Hierarchy Add Entity crea Entity 1 con No components yet — this entity is not drawn on the canvas y el lienzo sigue vacio; algo visible (cuadrado blanco) aparece solo tras anadir editor.Sprite2D desde un menu de 6 opciones sin descripciones (LogicBinding, Name, Visible, Sprite2D, Locked, Transform2D). Hay que hacer que el primer exito sea visible en un clic: plantilla por defecto con Transform y Sprite (o el menu agrupado con descripciones de lo que dibuja y lo que mueve, recomendados primero), conservando el catalogo tecnico completo como opcion avanzada.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear una entidad desde el CTA principal la muestra en el lienzo sin pasos intermedios
- [x] #2 El menu de componentes describe cada opcion en lenguaje de usuario y ordena lo visible primero
<!-- AC:END -->
