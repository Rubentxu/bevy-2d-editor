---
id: TASK-92
title: Undo desde el menu Edit no revierte el documento (Ctrl+Z si funciona)
status: Done
assignee: []
created_date: '2026-12-14T11:25:56Z'
updated_date: '2026-12-25T09:19:14Z'
labels:
  - ux
  - gui
  - area:frontend
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 92000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido UX ciclo 3 /tmp/ux-walkthrough-3.md (B3, F1): los atajos Ctrl+Z/Ctrl+Y funcionan al instante y los estados del menu Undo/Redo son honestos, pero el clic en Undo del menu Edit no revierte el documento (muestreado 8 s sin cambio; solo limpia la seleccion y suma 1 al log). Reproducido en 5 sesiones, con WASM rancio y fresco recompilado desde a1a4b51. Es el hallazgo principal del ciclo: una accion principal de edicion visible no hace lo que promete.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Clic en Undo del menu Edit revierte el ultimo cambio observable en canvas/inspector sin atajo de teclado, verificado por UI en un spec
- [x] #2 Redo desde menu rehace el cambio deshecho por el propio menu, con disponibilidad honesta de ambos items segun la pila
- [x] #3 Ctrl+Z/Ctrl+Y siguen funcionando y la regresion de menus focalizada queda en verde
<!-- AC:END -->


## Notas de implementacion

- **Causa raiz (no era el menu)**: los editores de campo del Inspector cometean en blur el mismo valor ya cometido si el foco saliá sin cambiar (ComponentEditor.tsx Vec2/Color/Number/String/Json + gemelo MaterialNumberField en ComponentCard.tsx). Al hacer clic en el disparador Edit, el blur creaba una entrada fantasma en el log y el Undo del menu la deshacia sin mover el documento. Ctrl+Z no sufria el fantasma porque no hay blur intermedio.
- **Fix**: cada editor con commit en blur guarda el ultimo valor cometido (useRef) y solo despacha si cambio; comportamiento intacto cuando el valor si cambia. Anchor/Bool (solo onChange) intactos. menus.ts y MenuBar.tsx sin tocar (menu y disponibilidad ya correctos).
- **Descartado**: la resolucion del editor local desde props tras undo externo sigue sin resincronizar (preexistente, fuera de alcance); el guard compara contra lo ultimo cometido por el propio editor.
- **Evidencia**: spec task92 rojo sobre base en AC1 (esperado 10, recibido 555 tras clic real en Undo) y verde tras el fix (Undo 555->10, Redo reaplica, Ctrl+Z intacto); regresion menu-controls + menu-visibility 48 passed (igual que base), task58 1 passed, task84 3 passed, scene-component-authoring 11 passed; tsc/eslint/prettier limpios. CI: primer intento fallo solo el flake F7/TASK-42; re-run (--failed) en verde completo.
- **Proceso**: el primer worker diagnostico la causa pero su whitelist no incluia ComponentEditor.tsx y su seguimiento murio por error de permisos del proveedor; un segundo worker completo el fix con whitelist ampliada reutilizando el spec rojo.
- **Merge**: PR #291 squash (`c4046f6`) en `origin/main`.
