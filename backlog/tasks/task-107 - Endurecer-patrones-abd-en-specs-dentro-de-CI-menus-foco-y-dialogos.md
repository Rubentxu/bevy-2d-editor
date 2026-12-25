---
id: TASK-107
title: 'Endurecer patrones (a)(b)(d) en specs dentro de CI: menus, foco y dialogos'
status: Done
assignee: []
created_date: '2026-12-14T22:20:26Z'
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
priority: medium
type: enhancement
ordinal: 107000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Seccion 3 del inventario: (a) clics de menu ciegos sin guardar en task83, task89, task31, task69, task72; (b) focus+teclado sin verificar foco en task42, task32, task67, task73; (d) 14 specs CI con dialogos sin ninguna asercion de foco (expectActive de task42 solo existe ahi). Patron ya diagnosticado: toggle+hover 200ms, foco robado por callbacks.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Cero ocurrencias sin guardar de patrones (a) y (b) en los archivos listados segun los grep del informe
- [x] #2 expectActive o toBeFocused en los flujos de dialogo de los 14 specs CI senalados
- [x] #3 Gates afectados en verde en dos ejecuciones consecutivas sobre la misma revision
<!-- AC:END -->

## Blocking slice (2026-12-15): product bug found via F3

La cohorte de main (cb1e3f2) y la de PR #302 cayeron en TASK-42 F3 con dos manifestaciones del mismo mecanismo: en main, el expectActive tras reabrir New Scene nunca vio el foco en el input en 30s (foco fijo en scene-tab-new-btn); en el PR, el foco llego al input pero la escena nunca se creo (timeout 10s en scene-tab-Task42 Scene). Causa raiz en useDialogKeyboard: el cleanup al cerrar con Escape agenda un rAF de restauracion de foco al opener (TASK-90); si el usuario reabre un dialogo modal antes de ese frame, el rAF roba el foco del input del dialogo nuevo al opener. Correccion: el rAF no re-afiirma el foco si ya hay un role=dialog aria-modal montado. Primer corte de esta tarea; el barrido de patrones (a)(b)(d) continua despues.

## Slice evidence (2026-12-15)

Corte bloqueante integrado en origin/main via PR #303 (squash 2eea60c): el rAF de restauracion de foco en useDialogKeyboard ya no roba el foco cuando hay un dialogo modal montado. Verificado en local (F3 x2, config TASK-42 16/16) y en la cohorte de CI de #303 (13/13). La tarea sigue In Progress: quedan los AC del barrido de patrones (a)(b)(d) en los specs listados.

## Scope split oleada endurecimiento (2026-12-15)

Unico dueno por archivo para paralelizar 107/108/109 sin colisiones. TASK-107 (este worker): patron (a) en task83-world-workspace, task89-honest-ui, task31-inspector-overrides, task69-asset-navigator, task72-export-render; patron (b) en task42-first-contact-a11y (residuos), task32-semantic-tokens, task67-logic-node-fields, task73-direct-logic-binding; patron (d) en bsn-roundtrip, multi-scene (+ su unico patron (c)), task28-document-navigation (+ su unico (c)), task71-export-dialog, task72-export-render, task79-instance-overrides; waitForTimeout de task73 (primer corte TASK-109, dueno aqui). Fuera de alcance: specs no cableados (promocion TASK-110..113).

## Slice evidencia 2 (2026-12-15): carrera Space/Enter en menu-visibility

La cohorte de PR #304 fallo solo en menu-visibility (1366x768): "Space activates the focused menu item" expiraba con el dropdown aun montado. El test verificaba foco con toBeFocused y luego page.keyboard.press(" "); entre ambas, una perdida de foco bajo carga deja document.activeElement fuera del item y el handler de MenuDropdown hace click() sobre eso (nada o el trigger), sin cerrar. Local 9/9 verde: es carrera de tiempo entre asercion y pulsacion. Correccion de patron (b): pulsar con locator.press sobre el propio item (enfoca y envia la tecla al elemento), conservando las aserciones de foco previas. Aplica a los tests Space y Enter del mismo archivo. El spec menu-visibility entra en el alcance de esta tarea solo para ese endurecimiento.

## Cierre (2026-12-15)

Patrones (a)/(b) endurecidos en los specs senalados (menus con espera observable, foco con expectActive/poll). Al fusionar con TASK-118 se elimino un helper duplicado `activeTestId` creado por el auto-merge (commit `ec6e5a2`). Gates afectados verdes en focal y en la corrida consolidada sobre `ec6e5a2`.

Evidencia de cierre: corrida PipelineK completa local SUCCESS sobre `ec6e5a2` (run `5e52c2b0-735a-41c5-9b5e-bc09deeb772e`, FULL_EXIT=0), que incluye las configs afectadas; verificacion focal previa por config sobre la misma revision consolidada. Integracion por cherry-pick desde la rama del worker/PR (sin GitHub Actions, norma TASK-121).
