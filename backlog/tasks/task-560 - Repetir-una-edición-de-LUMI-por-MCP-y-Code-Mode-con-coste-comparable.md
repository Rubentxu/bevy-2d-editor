---
id: TASK-560
title: Repetir una edición de LUMI por MCP y Code Mode con coste comparable
status: Done
assignee: []
created_date: '2026-12-27T08:58:01Z'
updated_date: '2026-12-27T11:11:27Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 560000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-06|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-06; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-176, TASK-177, TASK-185, TASK-189, TASK-195 · GAME-07, GAME-10, GAME-19, GAME-21 Elegir la interfaz más económica para mover una semilla y comprobar que el nivel sigue siendo ganable. Prueba del cliente MCP y programa acotado de Code Mode. Sin modificar el runner compartido en paralelo. - [ ] Partir de dos copias equivalentes. Descubrir herramientas por operación y permisos, sin fijar el número global de herramientas. - [ ] Mover la misma semilla a una posición alcanzable predefinida, verificar por lectura y partida. Probar revisión obsoleta sin sobrescribir. Comparar resultado y viajes de red por separado. - [ ] Code Mode solo con OpenSandbox autorizado. Ausencia queda NOT_RUN, nunca fallback local. Medir llamadas internas, coste total y reintentos. Traza de descubrimiento y escritura, versión y resultado del juego. Comparar coste solo con equivalencia funcional.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Partir de dos copias equivalentes. Descubrir herramientas por operación y permisos, sin fijar el número global de herramientas.
- [x] #2 Mover la misma semilla a una posición alcanzable predefinida, verificar por lectura y partida. Probar revisión obsoleta sin sobrescribir. Comparar resultado y viajes de red por separado.
- [x] #3 Code Mode solo con OpenSandbox autorizado. Ausencia queda NOT_RUN, nunca fallback local. Medir llamadas internas, coste total y reintentos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: commit 0650000. La misma edicion (semilla_3 translation.x 120->160 con guarda de revision) se aplico por SDK persistente, MCP stdio y Code Mode terminando byte-identicas (c0406d32), con ops/bytes/duracion por ruta medidos en el informe. Donde una ruta no alcanzaba el proveedor real, queda NOT_RUN nombrado, no fingido.
<!-- SECTION:FINAL_SUMMARY:END -->
