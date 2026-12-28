---
id: TASK-685
title: Semántica de comentarios de guion y corpus único de expansión
status: Done
assignee: []
created_date: '2026-12-28T12:42:05Z'
updated_date: '2026-12-28T13:46:49Z'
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
- [x] #1 Semántica de comentarios por línea definida y corpus único de expansión desplegado a los consumidores sin añadir SDK.
- [x] #2 Vectores de expansión procedentes de Rust compartidos; comentarios, comas, RESTART y versión desconocida comprobados.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Semántica por línea definida e implementada en play_script.rs y en el comparador agéntico (primer # abre comentario hasta fin de línea, también pegado/final); corpus único play_script_corpus.json fijado contra parse/expand Rust y consumido por ambos lados sin SDK nuevo. Evidencia: play_script 8 passed y self-test PASS reverificados. Sucesora creada TASK-693 para espejar la semántica en comparar-nivel3-rutas.mjs (fuera de la propiedad de esta tarea). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
