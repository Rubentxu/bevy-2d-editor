---
id: TASK-365
title: Cheat sheet incompleta y etiqueta Cmd+K incorrecta fuera de macOS
status: Done
assignee: []
created_date: '2026-12-24T19:39:24Z'
updated_date: '2026-12-25T09:19:51Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 365000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido real: Help tiene Cheat Sheet, About y Welcome Tour, y Escape cierra menus y dialogos en todos los casos probados, pero la cheat sheet omite Ctrl+S, Ctrl+P y F6-F10 que si ensenan los menus; la paleta se anuncia Cmd+K en Linux pese a funcionar con Ctrl+K. Hay que completar la cheat sheet desde el catalogo real de atajos (fuente unica, sin lista a mano paralela) y renderizar la etiqueta de modificador segun la plataforma con su fallback correcto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 La cheat sheet lista todos los atajos que los menus anuncian, generados desde el mismo catalogo
- [x] #2 En Linux la paleta se anuncia como Ctrl+K y sigue abriendo con Ctrl+K
<!-- AC:END -->
