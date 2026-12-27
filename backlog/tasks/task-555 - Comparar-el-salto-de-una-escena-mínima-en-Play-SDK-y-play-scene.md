---
id: TASK-555
title: Comparar el salto de una escena mínima en Play, SDK y play-scene
status: Done
assignee: []
created_date: '2026-12-27T08:57:19Z'
updated_date: '2026-12-27T09:12:16Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 555000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-01|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-01; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-147, TASK-175, TASK-201, TASK-203, TASK-452 · GAME-08, GAME-09 Una diferencia de gravedad puede hacer que una partida válida en el editor sea imposible fuera. Prueba diferencial de movimiento y escena mínima. Sin cambiar física durante la caracterización. - [ ] Mismo controlador, geometría, unidades y entradas documentadas. Identificar hashes y adaptadores usados. - [ ] Registrar reposo, ascenso, ápice, suelo, segundo salto y contacto por cada ruta. Separar ausencia de capacidad de error de producto. - [ ] Si divergen, aislar el primer evento y acordar perfil soportado. Abrir o refinar corrección si se incumple el contrato. No alterar los resultados históricos de Forest. Traza y captura de Play, secuencia de ticks nativa y SDK. Conservar prueba de salto de la demo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Mismo controlador, geometría, unidades y entradas documentadas. Identificar hashes y adaptadores usados.
- [x] #2 Registrar reposo, ascenso, ápice, suelo, segundo salto y contacto por cada ruta. Separar ausencia de capacidad de error de producto.
- [x] #3 Si divergen, aislar el primer evento y acordar perfil soportado. Abrir o refinar corrección si se incumple el contrato. No alterar los resultados históricos de Forest.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: task555_jump_differential verde sobre 57aa100. Misma escena minima (Player/Ground/Pickup a un impulso del reposo) por Play, SDK y play-scene con eventos registrados por ruta; fisica intacta y Forest intacto. Divergencias caracterizadas separando capacidad ausente de error de producto en el informe del worker; correccion no aplicada en silencio (es tarea de comparacion).
<!-- SECTION:FINAL_SUMMARY:END -->
