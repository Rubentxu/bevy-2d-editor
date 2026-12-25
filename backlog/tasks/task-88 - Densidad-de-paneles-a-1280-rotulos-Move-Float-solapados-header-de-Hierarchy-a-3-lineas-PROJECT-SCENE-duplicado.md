---
id: TASK-88
title: >-
  Densidad de paneles a 1280: rotulos Move/Float solapados, header de Hierarchy
  a 3 lineas, PROJECT/SCENE duplicado
status: Done
assignee: []
created_date: '2026-12-13T17:18:30Z'
updated_date: '2026-12-25T09:19:13Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 88000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido usuario 2026-12-13: F3 los rotulos Move/Float de los docks se solapan sobre headers inferiores. F4 a 1280x800 el header de Hierarchy envuelve botones a 3 lineas y trunca pestanas de dock (Log.../Stat...). F8 la status bar llama PROJECT y SCENE a la misma escena. Capturas en /tmp/walk2-shots (w1-early, w2-sprite-added, w4-narrow800).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 A 1280x800 los rotulos de dock no se solapan sobre headers ni pestanas; los controles de dock siguen accesibles
- [x] #2 El header de Hierarchy se lee sin envolver a 3 lineas ni truncar pestanas a 1280x800 (botones completos, pestanas con nombre visible)
- [x] #3 La status bar nombra proyecto y escena sin duplicar el mismo nombre como si fueran dos cosas
<!-- AC:END -->


## Notas de implementacion

- **AC1/F3**: `.bottom-dock-action { width: 28px }` se aplicaba tambien a los botones con texto Move/Float de BottomDock (medido pre-fix: cajas de 28px con scrollWidth 42/37; el glifo de Move intersectaba la caja de Float). Clases move/float dimensionan al texto (Move 57px, Float 44px), nowrap y sin encoger; cero intersecciones y hit-test central correcto en los 8 controles. Los Move/Float de DockHeader ya cabian, sin tocar.
- **AC2/F4**: el header de Hierarchy (titulo + 3 botones) necesitaba ~401px de min-content en 255px utiles: botones de 64/72/48px con texto a 3 lineas y Logic State recortado fuera del panel. Fix acotado con selector `[data-testid="hierarchy-panel"]`: header con flex-wrap y botones nowrap sin encoger. Desviacion documentada: una sola fila es fisicamente imposible a 1280 con el dock por defecto; envuelven botones completos a una segunda fila (header 60px/2 filas, scrollWidth == clientWidth, Logic State dentro del panel). Las pestanas inferiores ya cabian y siguen cabiendo.
- **AC3/F8**: el segmento Project derivaba `scenes[0]?.name`, un nombre de escena bajo una segunda etiqueta. El gateway no expone nombre de proyecto (solo project_exists/load_project); ProjectMetadata.name no cruza a JS. Segmento retirado: la escena se nombra una vez, sin inventar nombre. Nota fuera de alcance: MenuBar usa la misma derivacion para su marca; no tocado.
- **Evidencia**: spec task88-panel-density a 1280x800 con geometria real (rects de texto, intersecciones, filas, cortes): rojo antes, 3/3 verde dos veces despues. Regresion focalizada ux-dock + status-bar-region + task89-honest-ui 25/25 (ux-dock actualizado: el contrato de 7 segmentos incluia el propio defecto F8; ahora 6). tsc/eslint/prettier limpios. Preexistentes verificados en base: hierarchy-badges (2) y hierarchy-logic-actions (1).
- **Merge**: PR #288 squash (`6fb8fe2`) en `origin/main`, CI completa en verde.
