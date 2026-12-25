---
id: TASK-66
title: Editor de marcadores de clip en la seccion Animation
status: Done
assignee: []
created_date: '2026-12-13T08:02:27Z'
updated_date: '2026-12-25T09:19:11Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 66000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Backend listo (TASK-60: AnimationMarker name+elapsed_ms, sensor.animation_marker, emision probada) pero la GUI no expone ningun campo de marcador: AnimationClipSection.tsx:216 solo tile/duracion/bucle. Sin esto el circuito clip->marcador->logica es imposible por GUI. Patron a preservar: seccion autocontenida con role=status y testids clip-*.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se puede crear un marcador con nombre y tiempo (ms) sobre un clip existente desde la seccion Animation, y ver la lista de marcadores del clip
- [x] #2 Los marcadores creados persisten al guardar/recargar y la reproduccion en Play los dispara (observable: estado o contador visible)
- [x] #3 Nombres vacios o duplicados y tiempos fuera de rango dan error visible, no fracaso silencioso
- [x] #4 Sin Sprite2D o en hijos de instancia, la ausencia de la seccion queda explicada en texto, no en silencio
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-66)**: los marcadores ya viajaban en el JSON del clip (modelo+puentes); solo faltaba la superficie: editor en la seccion Animation (lista, alta, edicion inline, borrado) escribiendo por el canal existente upsert_animation_clip, con validacion cliente espejo de AnimationClip::validate y errores en el role=status existente.
- **Evidencia**: spec task66 en verde por UI (alta/edicion/borrado, disparo real marker_fires=1, persistencia guardar/recargar, nota sin Sprite2D); regresion TASK-59 en verde; tsc/eslint/prettier limpios. CI 13/13 en PR #264 (flake F7 del gate TASK-42 en el primer intento, ajeno; verde al relanzar solo ese job).
- **Residuales**: nota de hijo de instancia verificada por inspeccion sin cobertura E2E (exige maquinaria SceneInstance); recrear un clip existente lo redefine entero y descarta marcadores (patron previo, fuera de alcance); sin undo dedicado (mismo canal mark_dirty del resto de campos del clip).
- **Merge**: PR #264 squash en `origin/main`.
