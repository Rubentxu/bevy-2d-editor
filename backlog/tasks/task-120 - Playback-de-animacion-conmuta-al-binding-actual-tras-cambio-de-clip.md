---
id: TASK-120
title: 'Playback de animacion: conmutar al binding actual tras cambio de clip'
status: Done
assignee: []
created_date: '2026-12-15T12:00:00Z'
updated_date: '2026-12-25T09:19:16Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: high
type: task
ordinal: 120000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Hallazgo al integrar TASK-108/TASK-109: task59 falla dos veces en CI en el poll de finished tras seek (15 s) habiendo pasado en local y en la cohorte de #304. Causa raiz en advance_animation_clips (crates/editor-bevy/src/preview_runtime.rs): set_sprite_animation_clip invalida el estado de playback, pero un Seek posterior recrea el estado con binding.clip_name del binding aun no refrescado (snapshot previo al cambio de documento). Si el binding recreado es un clip looping ("walk"), el estado queda atrapado en ese clip: ningun tick lo conmuta al binding actual ("once") y finished nunca llega. En local el refresco de binding gana la carrera; en el runner lento no.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cuando binding.clip_name difiere del clip del estado vivo, el sistema de playback conmuta el estado al binding actual en el siguiente tick (conservando reloj e intencion de reproduccion), sin depender del timing de respawn
- [x] #2 task59 en verde dos veces consecutivas en local y en la cohorte de CI que lo ejercita
- [x] #3 Sin regresion en los gates de animacion existentes (task58/task60) ni en los tests unitarios del crate
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #308 (squash 4cc8ee1). Causa raiz: set_sprite_animation_clip invalida el estado, pero un Seek puede recrearlo desde un AnimationBinding aun no refrescado tras el cambio de documento; si ese clip es looping, finished nunca llega (fallo determinista por codigo, dependiente del timing de respawn; dos cohortes CI rojas con la misma firma). Fix: advance_animation_clips conmuta estados no intencionales al binding actual conservando reloj; marca intent_clip exime a los SetClip de logica. Verificado: cargo test -p editor-bevy --lib 428 passed; task59 2x y task60 1x en verde en local con WASM reconstruido; cohorte de #308 13/13 en CI (task59 incluido). La primera version de la guarda (sin exencion intent) rompia task60 en local y se refino antes de integrar.
