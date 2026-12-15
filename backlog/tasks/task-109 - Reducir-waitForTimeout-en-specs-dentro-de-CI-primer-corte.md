---
id: TASK-109
title: Reducir waitForTimeout en specs dentro de CI (primer corte)
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:34Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: low
ordinal: 109000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3 extra: 539 waitForTimeout en total en frontend/tests. Primer corte en specs CI: task59 (15), task80 (11), task60 (11), task58 (11), task63 (7), y el resto de EN_CI_VERDE con >=5 (task57, task73, task70, task65). Cada sleep fijo es una carrera encubierta y tiempo perdido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Archivos del primer corte sin waitForTimeout salvo justificacion comentada en el propio spec
- [ ] #2 Esperas sustituidas por expect/poll sobre estado observable real
- [ ] #3 Gates afectados en verde en dos ejecuciones consecutivas sin inflar el tiempo total de la cohorte
<!-- AC:END -->

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo. TASK-109 (este worker): waitForTimeout en task59-animation-clips (15), task80-auto-layer-search (11), task60-animation-logic (11), task58-sprite-material (11), task63-texture-profiles (7), task57-sprite-image (6), task65-png-route. task73 lo cubre TASK-107 y task70 TASK-108 como duenos de archivo. Incluye el unico patron (c) de task59 (dueno del archivo) y patron (d) de task65 si hay flujo de dialogo.
