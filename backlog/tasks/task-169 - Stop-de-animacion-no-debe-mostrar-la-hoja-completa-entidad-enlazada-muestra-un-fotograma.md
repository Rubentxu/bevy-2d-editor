---
id: TASK-169
title: >-
  Stop de animacion no debe mostrar la hoja completa: entidad enlazada muestra
  un fotograma
status: Done
assignee: []
created_date: '2026-12-16T19:27:17Z'
updated_date: '2026-12-25T09:19:20Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: feature
ordinal: 169000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: observacion del operador en la demo (2026-12-16): tras Stop se ven dos personajes (la hoja player-sheet.png entera). Causa verificada en preview_runtime.rs: TASK-59 AC2 ordena al parar volver al sprite de autoria, y el asset de autoria de una entidad con clip es la hoja completa con rect None; TASK-150 solo aplico el poster de primer fotograma a entidades nunca paradas y conservo expresamente la restauracion de autoria tras Stop/salida de Play (ANIMATION_STOPPED_CLIPS). En editores habituales (Unity/Godot) una entidad con animacion muestra siempre un fotograma recortado del atlas, tambien en Edit y tras parar. Correccion: una entidad con clip definido muestra siempre un unico fotograma (poster fotograma 0 en Edit; Pause conserva el fotograma actual); la hoja entera solo aparece si no hay clip o si el asset de autoria es una imagen unica sin clip. No tocar TASK-59 historico: esta tarea refina su AC2 para entidades enlazadas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tras Stop de clip (Inspector) y tras salir de Play, una entidad con clip muestra un unico fotograma (poster), nunca la hoja completa con rect None
- [x] #2 En Edit sin Play previo se mantiene el poster de TASK-150 (primer frame tras cargar = frame estable)
- [x] #3 Entidad sin clip o con clip_auto_play false conserva su sprite de autoria tal cual (imagen unica o color)
- [x] #4 Pause sigue congelando el fotograma actual; reanudar/seek/play se comportan como antes
- [x] #5 Tests Rust de animation_clip actualizados en verde (restore/poster/stop) y spec GUI de la demo en verde sin duplicados tras Stop
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado en main: e53558e fix(preview) poster tras Stop/salida de Play (registro ANIMATION_STOPPED_CLIPS eliminado, gate solo auto_play; evidencia worker: Rust animation_clip 13 passed, spec task150 1 passed hash 5d822a6e). e2e3e57 spec TASK-59 actualizada a la nueva semantica (1 passed). Pendiente: cierre formal tras gate final verde sobre la revision consolidada. Gate previo a549cd1 rojo solo en playwright sh-6 por defectos deterministas ajenos (code-editor x3, import-dialog S2), en diagnostico por workers separados.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Integrado en main: e53558e (poster fotograma 0 tras Stop/salida de Play, registro ANIMATION_STOPPED_CLIPS eliminado) + e2e3e57 (spec TASK-59 a la nueva semantica). Evidencia: Rust animation_clip 13 passed; spec task150 1 passed (hash 5d822a6e tras Stop en Player/Coin/Goal); spec task59 1 passed. Gate PipelineK final sobre la revision consolidada pendiente en el momento del cierre de codigo; el cierre de backlog acompana a esa revision.
<!-- SECTION:FINAL_SUMMARY:END -->
