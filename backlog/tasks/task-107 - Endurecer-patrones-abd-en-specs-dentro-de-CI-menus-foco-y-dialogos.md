---
id: TASK-107
title: 'Endurecer patrones (a)(b)(d) en specs dentro de CI: menus, foco y dialogos'
status: In Progress
assignee: []
created_date: '2026-12-14T22:20:26Z'
labels:
  - ux
  - gui
  - tests
dependencies:
  - TASK-99
priority: medium
ordinal: 107000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3 del inventario: (a) clics de menu ciegos sin guardar en task83, task89, task31, task69, task72; (b) focus+teclado sin verificar foco en task42, task32, task67, task73; (d) 14 specs CI con dialogos sin ninguna asercion de foco (expectActive de task42 solo existe ahi). Patron ya diagnosticado: toggle+hover 200ms, foco robado por callbacks.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cero ocurrencias sin guardar de patrones (a) y (b) en los archivos listados segun los grep del informe
- [ ] #2 expectActive o toBeFocused en los flujos de dialogo de los 14 specs CI senalados
- [ ] #3 Gates afectados en verde en dos ejecuciones consecutivas sobre la misma revision
<!-- AC:END -->

## Blocking slice (2026-12-15): product bug found via F3

La cohorte de main (cb1e3f2) y la de PR #302 cayeron en TASK-42 F3 con dos manifestaciones del mismo mecanismo: en main, el expectActive tras reabrir New Scene nunca vio el foco en el input en 30s (foco fijo en scene-tab-new-btn); en el PR, el foco llego al input pero la escena nunca se creo (timeout 10s en scene-tab-Task42 Scene). Causa raiz en useDialogKeyboard: el cleanup al cerrar con Escape agenda un rAF de restauracion de foco al opener (TASK-90); si el usuario reabre un dialogo modal antes de ese frame, el rAF roba el foco del input del dialogo nuevo al opener. Correccion: el rAF no re-afiirma el foco si ya hay un role=dialog aria-modal montado. Primer corte de esta tarea; el barrido de patrones (a)(b)(d) continua despues.

## Slice evidence (2026-12-15)

Corte bloqueante integrado en origin/main via PR #303 (squash 2eea60c): el rAF de restauracion de foco en useDialogKeyboard ya no roba el foco cuando hay un dialogo modal montado. Verificado en local (F3 x2, config TASK-42 16/16) y en la cohorte de CI de #303 (13/13). La tarea sigue In Progress: quedan los AC del barrido de patrones (a)(b)(d) en los specs listados.

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo para paralelizar 107/108/109 sin colisiones. TASK-107 (este worker): patron (a) en task83-world-workspace, task89-honest-ui, task31-inspector-overrides, task69-asset-navigator, task72-export-render; patron (b) en task42-first-contact-a11y (residuos), task32-semantic-tokens, task67-logic-node-fields, task73-direct-logic-binding; patron (d) en bsn-roundtrip, multi-scene (+ su unico patron (c)), task28-document-navigation (+ su unico (c)), task71-export-dialog, task72-export-render, task79-instance-overrides; waitForTimeout de task73 (primer corte TASK-109, dueno aqui). Fuera de alcance: specs no cableados (promocion TASK-110..113).
