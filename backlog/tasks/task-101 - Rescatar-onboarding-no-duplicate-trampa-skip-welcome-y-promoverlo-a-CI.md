---
id: TASK-101
title: Rescatar onboarding-no-duplicate (trampa skip-welcome) y promoverlo a CI
status: Done
assignee: []
created_date: '2026-12-14T22:19:46Z'
updated_date: '2026-12-25T09:19:14Z'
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
ordinal: 101000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 2.5 del inventario: SPEC_BUG 2/4. El beforeEach limpia flags y recarga sobre /?skip-welcome=1; la query persiste en reload y WelcomeOverlay suprime el overlay que el spec luego exige visible (:90,:109). El spec se sabotea a si mismo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 onboarding-no-duplicate en verde en dos ejecuciones consecutivas
- [x] #2 Tras limpiar flags navega a / sin skip-welcome y ejercita el no-duplicado real del overlay
- [x] #3 Corre en CI en un paso nombrado integrado en origin/main
<!-- AC:END -->

## Evidence

Integrado en origin/main via PR #297 (squash 11a175c): el beforeEach navega a / sin ?skip-welcome=1 tras limpiar flags OPFS (page.reload conservaba la query y suprimia el overlay exigido en :90/:109); aserciones intactas. Verificado por el worker 4 passed en dos ejecuciones consecutivas y en CI 13/13 dentro de la cohorte. Incluye endurecimiento de integracion: dropdown de menu acotado por aria-label en los specs de TASK-96 y TASK-98 (openMenu aceptaba cualquier dropdown; tras Load devolvia el de File y el clic al item moria por timeout de 600s en CI).
