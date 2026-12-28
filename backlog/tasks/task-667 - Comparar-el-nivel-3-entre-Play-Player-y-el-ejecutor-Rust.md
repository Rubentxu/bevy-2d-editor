---
id: TASK-667
title: Comparar el nivel 3 entre Play, Player y el ejecutor Rust
status: Done
assignee: []
created_date: '2026-12-28T09:38:49Z'
updated_date: '2026-12-28T11:21:52Z'
labels:
  - paridad
  - r24
  - r24-15a
dependencies:
  - TASK-659
priority: medium
ordinal: 667000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-15a · El paquete ya acredita ocho niveles y los lotes agénticos se prueban aparte. Falta comparar la misma intención entre rutas.
Usar el guion de TASK-643 desde Play y Player, y la ruta Rust de CLI. Definir una traza común por revisión, reglas, entrada, tick y progreso. Distinguir los tokens de los pasos físicos. Mantener los ocho niveles y la partida humana independientes.
Antecedentes TASK-637
Base 1245cc5 · scripts/validar-qa01-637.mjs:13
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se contrasta victoria con 4 de 4 en el nivel 3 de la base. El mismo comparador admite los otros siete guiones sin copiarlos.
- [x] #2 Una divergencia identifica la primera diferencia y una ruta no ejecutada queda NOT_RUN, sin heredar el resultado de otra.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Comparador scripts/comparar-nivel3-rutas.mjs con traza común (revisión, reglas, entrada por play_script.rs, tick_token/paso_fisico, progreso). Las tres rutas ganan nivel-3 4/4 ticks=76 y --all acredita los ocho niveles sin copiar guiones; rutas no ejecutadas (playtest_cli_replay, ventana_player, humano) quedan NOT_RUN sin heredar. Supervisor reverificó: --self-test exit 0 y corrida nivel-3 veredicto PASS divergencias=0. Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
