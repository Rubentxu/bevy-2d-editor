---
id: TASK-101
title: Rescatar onboarding-no-duplicate (trampa skip-welcome) y promoverlo a CI
status: In Progress
assignee: []
created_date: '2026-12-14T22:19:46Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: high
ordinal: 101000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.5 del inventario: SPEC_BUG 2/4. El beforeEach limpia flags y recarga sobre /?skip-welcome=1; la query persiste en reload y WelcomeOverlay suprime el overlay que el spec luego exige visible (:90,:109). El spec se sabotea a si mismo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 onboarding-no-duplicate en verde en dos ejecuciones consecutivas
- [ ] #2 Tras limpiar flags navega a / sin skip-welcome y ejercita el no-duplicado real del overlay
- [ ] #3 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->
