---
id: TASK-91
title: 'Items de menu muertos sin explicacion: Quit, Toggle Tools (F7), Run Pause/Step'
status: Done
assignee: []
created_date: '2026-12-14T03:57:04Z'
updated_date: '2026-12-25T09:19:14Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 91000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Re-recorrido final de journeys sobre main@3de818f (informe /tmp/ux-rewalk-final.md, friccion F-final-1): File->Quit (browser), View->Toggle Tools (F7) y Run->Pause/Step estan disabled:true hardcodeado en frontend/src/data/menus.ts (lineas 170, 247, 373-374) sin onClick ni explicacion, siempre deshabilitados. Contrasta con el patron honesto del propio menu (Undo/Redo y toggles se deshabilitan solo sin handler o sin disponibilidad real). La pausa real de animacion vive en la seccion de clip, no en Run. Decision por item: cablear si existe capacidad real (pausa del preview en Play; toggle de panel de herramientas si existe) con disponibilidad honesta en funcion del estado, o retirar el item si no hay capacidad (Quit en browser no tiene accion real). Sin items muertos permanentes sin explicacion en los menus File/View/Run.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Ningun item de File/View/Run esta permanentemente deshabilitado sin handler ni explicacion: cada item o ejecuta una accion real por UI o no existe
- [x] #2 Si Pause/Step o Toggle Tools se cablean, su disponibilidad refleja el estado real (p. ej. Pause solo en Play) y la accion se demuestra por UI en un spec
- [x] #3 Los items retirados no dejan referencias colgadas (handlers, testids ni specs que los exijan rotos); la regresion de menus focalizada queda en verde
<!-- AC:END -->


## Notas de implementacion

- **Decision por item (evidencia: re-walk final F-final-1)**:
  - File->Quit (browser): RETIRADO. Un tab de navegador no tiene accion real de salir; ausencia honesta sobre decoracion muerta.
  - Run->Pause/Step: RETIRADOS. No existe ruta global de pausa/step del preview en el puente (solo entrar/salir de Play y la pausa por clip en el Inspector, que ya funciona). Sin ruta real solo podian estar deshabilitados siempre.
  - View->Toggle Tools (F7): CABLEADO a la capacidad real existente, `dock.toggleBottom()`, la misma ruta que el atajo F7 ya conducia (useKeyboardShortcuts). Disponibilidad honesta (`disabled` solo sin handler) y testid `menu-toggle-tools`. Prop opcional `onToggleBottomDock` por AppShell -> AppHeader -> MenuBar -> menus, mismo patron que los toggles existentes.
- **Specs ajustados solo donde exigian el contrato muerto**: menu-controls (Toggle Tools habilitado; Pause/Step ausentes) y menu-visibility (Pause/Step con count 0; Export Rust como ultimo item de File).
- **Evidencia**: spec task91-menu-honesty 3/3 (File sin Quit y todo habilitado; Toggle Tools conmuta el dock inferior por UI real; Run sin Pause/Step y Play habilitado); regresion menu-controls 3/3 y menu-visibility 45/45 en local; tsc/eslint/prettier limpios. CI: el gate task91 paso en la primera subida; la cohorte fallo por el flake conocido TASK-71 (timeout de click 600s; verificado 1/1 en local sobre la rama) y el re-run (--failed) cerro en verde completo.
- **Incidencia de proceso**: el worker ejecuto la implementacion pero su informe fallo por rate-limit del proveedor (429); la integracion reviso el diff contra whitelist y re-ejecuto las verificaciones antes del PR.
- **Merge**: PR #289 squash (`444ba00`) en `origin/main`, CI completa en verde tras re-run.
