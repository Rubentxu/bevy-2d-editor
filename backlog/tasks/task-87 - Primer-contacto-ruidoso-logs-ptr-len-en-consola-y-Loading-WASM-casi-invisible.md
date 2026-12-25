---
id: TASK-87
title: 'Primer contacto ruidoso: logs ptr/len en consola y Loading WASM casi invisible'
status: Done
assignee: []
created_date: '2026-12-13T17:18:26Z'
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
ordinal: 87000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recorrido usuario 2026-12-13: F2 la consola escupe [bridge] cmdView/evtView ptr=... len=... desde el arranque, visible sobre el trabajo del usuario nuevo. F9 el texto Loading WASM del lienzo tiene contraste casi nulo en frio (puede parecer roto). Sospecha sin reproducir limpiamente: doble saludo Welcome mas banner inferior de onboarding.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En arranque limpio la consola no muestra ruido ptr/len para el usuario (gate por nivel/dev o eliminacion, sin perder diagnostico util)
- [x] #2 El estado de carga es legible (contraste suficiente) en frio y en caliente
- [x] #3 Welcome y banner de onboarding no se solapan en doble saludo (o se documenta por que ambos existen)
<!-- AC:END -->


## Notas de implementacion

- **AC1 (ruido ptr/len)**: los unicos logs vivian en engine-bridge.ts tras create_buses/refreshViews, incondicionales. Ahora gateados por opt-in explicito `import.meta.env.DEV && ?debug-bridge=1` (un gate solo-DEV no bastaba: los specs corren contra dev server). El resto de logs `[bridge]` de ciclo de vida quedan intactos.
- **AC2 (Loading WASM)**: causa raiz — el literal heredaba `--color-ink`, que en tema claro pasa a oscura mientras `.canvas-container` se queda siempre en `#0a0a14`; en primera visita con preferencia clara el texto era casi invisible. Span `.engine-loading` con `data-testid=engine-loading` y `role=status`, color explicito `#f5f7fa` independiente del tema. Contraste calculado 18.35:1.
- **AC3 (doble saludo)**: NO reproducido, sin cambio de codigo. Welcome y banner son secuenciales por diseno: WelcomeDismissalContext impone exclusion mutua (isChecking oculta ambos durante la lectura OPFS; welcomeVisible oculta el banner) y AppShell monta exactamente uno de cada bajo un unico provider. La spec muestrea visibilidad desde el primer paint (intervalo 20 ms + MutationObserver) en contexto fresco: cero muestras con ambos visibles.
- **Evidencia**: spec task87 (3 passed: consola limpia, contraste WCAG computed-style frio y caliente con tema claro forzado e import WASM retenido, muestreo doble saludo); regresion ux-welcome 3/3 y engine.spec bridge-log 1 passed; tsc/eslint/prettier limpios. CI: primer intento fallo el gate TASK-42 (flake F7 conocido); verificado en local 16/16 sobre la rama y re-run de cohorte en verde.
- **Hallazgo fuera de alcance**: onboarding-no-duplicate.spec.ts 2 failed/2 passed identico en la base (su beforeEach recarga conservando ?skip-welcome=1, la misma trampa ya corregida en ux-welcome). No tocado (fuera de whitelist).
- **Merge**: PR #287 squash (`4566ece`) en `origin/main`; cohorte completa en verde tras re-run (--failed) del intento con flake F7.
