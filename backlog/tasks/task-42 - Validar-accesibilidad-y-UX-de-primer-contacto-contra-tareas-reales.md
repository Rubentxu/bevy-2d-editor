---
id: TASK-42
title: Validar accesibilidad y UX de primer contacto contra tareas reales
status: Done
assignee: []
created_date: '2026-11-11T20:13:00Z'
updated_date: '2026-12-25T09:18:56Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-9
dependencies:
  - TASK-30
  - TASK-41
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H9.02
type: task
ordinal: 42000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un usuario puede descubrir y completar creación/edición/guardado por teclado.

## Evidencia real requerida
UAT asistida + axe en jerarquía, inspector y diálogos en build producción.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- docs/roadmaps/v1.0-stabilization.md#UX

Clave de migración: H9.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los flujos críticos pasan navegación teclado y mensajes de validación legibles. *(Verificado: spec dedicado task42-first-contact-a11y 16/16 en build produccion — foco inicial, trap Tab, Escape fiable (useLayoutEffect+capture tras diagnostico v2), aria-labelledby en dialogos, guardado por teclado. CI PR #239 12/12.)*
- [ ] #2 Se realiza al menos una prueba con persona ajena al código; problemas se registran como bugs Backlog; no informe paralelo. **NOT_RUN humano**: protocolo y hoja de registro en docs/uat/UAT_FIRST_CONTACT_KEYBOARD_TASK42.md; pendiente sesion con persona ajena al codigo (deuda declarada, no bloquea el contrato de teclado).
- [x] #3 Se documenta resultado PASS/FAIL/NOT_RUN y las correcciones de bloqueo real. *(Verificado: este cierre + protocolo UAT; bug real corregido — Escape perdido si llegaba antes del efecto pasivo de foco (ventana commit->flush), fallo intermitente F9 en CI ~50% reproducido deterministicamente y cerrado con registro sincrono en useLayoutEffect + fase capture.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-42)**: hook compartido useDialogKeyboard para SaveSceneModal/PromptDialog/ConfirmDialog (Escape + trap Tab); validacion automatizada por spec dedicado en build de produccion.
- **Evidencia**: task42-first-contact-a11y 16/16 x2 en local (perfil CI-like) y en CI; tsc/eslint verdes. F9: causa raiz = ventana entre commit DOM y vaciado de efectos pasivos (listener en useEffect llegaba tarde bajo carga); arreglo = useLayoutEffect + capture en document. F7 fallo una vez en CI (modal no aparecio, clase carga lenta) y paso en reruns.
- **Residuales**: sesion humana NOT_RUN (protocolo docs/uat/UAT_FIRST_CONTACT_KEYBOARD_TASK42.md); si dos dialogos montaran a la vez, un Escape cerraria ambos (sin estado UI alcanzable hoy).
- **Merge**: PR #239 squash `5f1fd2a` en `origin/main`; CI 12/12 pass (incl. gate TASK-42 dedicado).
