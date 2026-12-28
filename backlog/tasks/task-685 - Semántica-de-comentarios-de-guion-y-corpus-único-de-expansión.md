---
id: TASK-685
title: Semántica de comentarios de guion y corpus único de expansión
status: To Do
assignee: []
created_date: '2026-12-28T12:42:05Z'
labels:
  - play-script
  - r25
  - r25-15
dependencies: []
priority: low
ordinal: 685000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R25-15 · crates/editor-bevy/src/play_script.rs:51 y scripts/comparar-nivel3-agentico.mjs:143 descartan solo la palabra que empieza con #; el comentario «# avance inicial» aporta dos órdenes inesperadas. Definir semántica de comentarios por línea y desplegar corpus único.
Base 5fad479
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Semántica de comentarios por línea definida y corpus único de expansión desplegado a los consumidores sin añadir SDK.
- [ ] #2 Vectores de expansión procedentes de Rust compartidos; comentarios, comas, RESTART y versión desconocida comprobados.
<!-- AC:END -->
