---
id: TASK-693
title: Espejar la semántica de comentarios de guion en comparar-nivel3-rutas.mjs
status: Done
assignee: []
created_date: '2026-12-28T13:44:27Z'
updated_date: '2026-12-28T14:04:25Z'
labels:
  - sucesora-r25
  - play-script
dependencies: []
priority: low
ordinal: 693000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-685 (R25-15). scripts/comparar-nivel3-rutas.mjs:140 conserva el parseEntrada antiguo que descarta solo la palabra que empieza con #, con el mismo defecto subsanado en play_script.rs y en comparar-nivel3-agentico.mjs: un comentario como «# avance inicial» aportaría órdenes inesperadas AVANCE e INICIAL. Espejar la semántica por línea (primer # abre comentario hasta fin de línea) y consumir el corpus único crates/editor-bevy/play_script_corpus.json. Antecedentes TASK-685, TASK-667. Base c42109c+ · scripts/comparar-nivel3-rutas.mjs:140.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El parseEntrada de comparar-nivel3-rutas.mjs corta en el primer # de cada línea y consume el corpus único, con los mismos casos que el comparador agéntico (comentario de varias palabras, comentario final, # pegado, comas, RESTART).
- [x] #2 El --self-test del comparador de rutas fija los casos de comentario y la corrida nivel-3 sigue PASS con 0 divergencias frente a Play/Player/ejecutor.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
parseEntrada espeja la semántica por línea de play_script.rs y consume el corpus único (falla cerrado si falta). Evidencia: --self-test PASS con casos 693 y corrida nivel-3 reverificada por el supervisor (--skip-build): veredicto PASS divergencias=0 en play/player/ejecutor_rust_cli (win 4/4 ticks=76). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
