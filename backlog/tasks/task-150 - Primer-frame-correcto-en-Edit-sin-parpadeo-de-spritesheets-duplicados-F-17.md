---
id: TASK-150
title: Primer frame correcto en Edit (sin parpadeo de spritesheets/duplicados F-17)
status: Done
assignee: []
created_date: '2026-12-16T16:02:07Z'
updated_date: '2026-12-25T09:19:18Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 150000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Origen: F-17 del TASK-144 (spritesheets duplicadas en el primer frame de Edit). Revisar que el primer render tras cargar escena no pinte estado transitorio/duplicado. Criterio falsable: captura del primer frame tras Load == captura estable sin duplicados.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El primer frame tras cargar coincide con el estado estable (sin duplicados)
- [ ] #2 Spec de carga de escena en verde
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Integrado 44bbf1e + cableado PipelineK: causa raiz reproducida en el primer frame (hoja entera duplicada en Edit: dos jugadores/monedas/banderas). spawn_entity/spawn_preview_entity insertaban el sprite authored con rect None y advance_animation_clips solo creaba estado al entrar en Play con auto_play, asi que en Edit la rama sin estado restauraba authored permanentemente; Play si aplicaba el rect antes del primer render. Arreglo en el camino de spawn/reproduccion, sin segundo sistema de clips ni parche UI: apply_clip_poster_frame (primer frame del clip con la misma resolucion de atlas/rect que la reproduccion) aplicado en spawn cuando should_show_clip_poster lo autoriza (captura authored previa intacta para el Stop de TASK-59), reaplicado en la rama sin estado de advance_animation_clips, y registro ANIMATION_STOPPED_CLIPS (Stop explicito o salida de Play conservan la restauracion authored de TASK-59; Start/Seek/SetClip/Play lo limpian; reenlazar a otro clip vuelve a mostrar poster). Verificacion: Rust animation_clip_tests 13 passed (3 nuevos: poster en spawn, gate auto_play/stop, clip desconocido intacto) + restore_returns_authored_sprite intacto; GUI spec nueva 1 passed con primer frame = frame estable (hash identico 5d822a6e, interiores de frame 0 exactos, sin estado de reproduccion en Edit para Player/Coin/Goal); regresion TASK-59 verde en segunda corrida (la primera cayo por carrera de temporizacion de la propia spec en A@realtime-f2, declarado). Capturas /tmp/ux-fix-150/ verificadas (antes: hojas duplicadas; despues: un sprite por entidad). Declarado: tras Stop/salida de Play, Edit vuelve a la hoja authored por contrato TASK-59 — la redaccion general de F-17 queda acotada al primer frame tras cargar; con clip_auto_play false no hay poster (se muestra authored, igual que el still de Play).
<!-- SECTION:NOTES:END -->
