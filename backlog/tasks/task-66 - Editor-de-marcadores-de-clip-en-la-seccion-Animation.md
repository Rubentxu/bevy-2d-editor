---
id: TASK-66
title: Editor de marcadores de clip en la seccion Animation
status: In Progress
assignee: []
created_date: '2026-12-13T08:02:27Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 66000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Backend listo (TASK-60: AnimationMarker name+elapsed_ms, sensor.animation_marker, emision probada) pero la GUI no expone ningun campo de marcador: AnimationClipSection.tsx:216 solo tile/duracion/bucle. Sin esto el circuito clip->marcador->logica es imposible por GUI. Patron a preservar: seccion autocontenida con role=status y testids clip-*.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se puede crear un marcador con nombre y tiempo (ms) sobre un clip existente desde la seccion Animation, y ver la lista de marcadores del clip
- [ ] #2 Los marcadores creados persisten al guardar/recargar y la reproduccion en Play los dispara (observable: estado o contador visible)
- [ ] #3 Nombres vacios o duplicados y tiempos fuera de rango dan error visible, no fracaso silencioso
- [ ] #4 Sin Sprite2D o en hijos de instancia, la ausencia de la seccion queda explicada en texto, no en silencio
<!-- AC:END -->
