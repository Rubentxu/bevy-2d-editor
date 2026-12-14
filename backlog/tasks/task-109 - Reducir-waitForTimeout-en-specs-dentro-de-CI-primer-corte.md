---
id: TASK-109
title: Reducir waitForTimeout en specs dentro de CI (primer corte)
status: To Do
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
