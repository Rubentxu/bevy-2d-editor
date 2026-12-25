---
id: TASK-109
title: Reducir waitForTimeout en specs dentro de CI (primer corte)
status: Done
assignee: []
created_date: '2026-12-14T22:20:34Z'
updated_date: '2026-12-25T09:19:21Z'
labels:
  - ux
  - gui
  - tests
  - area:frontend
  - clase:enhancement
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-99
priority: low
type: enhancement
ordinal: 109000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3 extra: 539 waitForTimeout en total en frontend/tests. Primer corte en specs CI: task59 (15), task80 (11), task60 (11), task58 (11), task63 (7), y el resto de EN_CI_VERDE con >=5 (task57, task73, task70, task65). Cada sleep fijo es una carrera encubierta y tiempo perdido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Archivos del primer corte sin waitForTimeout salvo justificacion comentada en el propio spec
- [x] #2 Esperas sustituidas por expect/poll sobre estado observable real
- [x] #3 Gates afectados en verde en dos ejecuciones consecutivas sin inflar el tiempo total de la cohorte
<!-- AC:END -->

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo. TASK-109 (este worker): waitForTimeout en task59-animation-clips (15), task80-auto-layer-search (11), task60-animation-logic (11), task58-sprite-material (11), task63-texture-profiles (7), task57-sprite-image (6), task65-png-route. task73 lo cubre TASK-107 y task70 TASK-108 como duenos de archivo. Incluye el unico patron (c) de task59 (dueno del archivo) y patron (d) de task65 si hay flujo de dialogo.

## Evidence

Integrado en origin/main via PR #304 (squash 55be25c). waitForTimeout en los 7 archivos del corte: 66 -> 2 (task59 15->1 y task60 11->1, ambos justificados y comentados en el spec: hold tras clip once y reloj congelado en pausa, sin senal observable); task57/58/63/65/80 a cero. Incluye patron (c) de task59 y (d) de task65 por reparto de archivo. Worker verifico cada gate dos veces en verde con duraciones comparables o menores; la cohorte de #304 cerro 13/13 tras rebase sobre el fix de menu-visibility (#305). Los sleeps de task70 y task73 los cubren TASK-108 y TASK-107 como duenos de archivo.
