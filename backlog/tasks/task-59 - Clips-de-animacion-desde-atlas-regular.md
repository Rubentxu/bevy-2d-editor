---
id: TASK-59
title: Clips de animacion desde atlas regular
status: In Progress
assignee: []
created_date: '2026-12-12T23:25:59Z'
updated_date: '2026-12-13T02:56:49Z'
labels: []
dependencies:
  - TASK-57
ordinal: 59000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: crear clips con nombre desde un atlas regular, con fotogramas, duracion por fotograma y bucle. Primer corte acotado: no se promete el flujo Aseprite completo (trim, rotacion, direccion de tags, PNG materializado); el importador actual solo aporta metadatos/drafts y eso no demuestra un reproductor. La herramienta conserva datos simples en el modelo y el adapter elige la reproduccion que los respeta. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-04.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se pueden crear clips con nombre sobre un atlas regular definiendo fotogramas, duracion por fotograma y bucle.
- [ ] #2 La reproduccion avanza fotogramas segun la duracion, respeta el bucle y al parar vuelve al estado visual de autoria.
- [ ] #3 Dos entidades que usan la misma definicion de clip mantienen reproduccion independiente.
- [ ] #4 Los clips se guardan y recargan con la escena conservando nombre, fotogramas, duraciones y bucle.
<!-- AC:END -->
