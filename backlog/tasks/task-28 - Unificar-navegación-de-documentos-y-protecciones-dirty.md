---
id: TASK-28
title: Unificar navegación de documentos y protecciones dirty
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:57Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:roadmap-v1
milestone: m-6
dependencies:
  - TASK-27
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H6.04
type: enhancement
ordinal: 28000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Tabs soportan abrir/cerrar con seguridad entre Scene/Asset/Logic sin perder edición.

## Evidencia real requerida
Playwright con scene y asset sucios, modal Save/Discard/Cancel, reload y undo.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/SceneTabs.tsx#SceneTabs

Clave de migración: H6.04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Se implementa únicamente el recorrido validado por H6.03; si KEEP_AS_IS se transforma en reparación de dirty guards. *(Verificado: consolidado el prototipo ADAPT de TASK-27 sin reescritura ActiveDocument; slices: 2 code dirty guard DONE, 1 logic keep-alive NOT done (picker remount, residual), 3 solo retirado el duplicado sin usar de App.tsx.)*
- [x] #2 Cambiar/crear/cerrar no pierde cambios ni selecciona un documento incorrecto. *(Verificado: 13 journeys task28 — guardas por tab/paleta/puente/segundo asset/escena sucia/escena nueva/borrado/cierres/codigo con persistencia OPFS; falsaciones restauradas en verde. Reparaciones: prompt de escena muerta en UI, capa code-files muerta (Map JS), boton crear inerte, race Ctrl+digitos, poll 5s.)*
- [x] #3 Play y Edit no se confunden con tipos de documento. *(Verificado: play no crea tabs task27-doc-tab-play/-world; Stop vuelve al documento previo con seleccion, ya no fijo a escena.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-28)**: recorrido validado TASK-27 consolidado; requestMode unico con guardas asset+code en todas las vias (tabs, Ctrl+digitos, menus, paleta, inspector, validacion, busqueda, puente de tests guardado por decision expresa).
- **Evidencia**: task28-document-navigation 13 journeys; corrida combinada 57 passed (task28+multi-scene+mode-context-bar+app-characterization); TASK-27 7/7; tsc/eslint/prettier/build:check verdes. NOT_RUN: suite completa/@full, keyboard-shortcuts (3 preexistentes TASK-27), code-editor.spec (@full, testids obsoletos).
- **Residuales**: logic keep-alive (slice 1) pendiente; cambio de fichero intra-CodeEditor sin guarda; borrado de escena no-actual apoyado en flag transitorio backend; flag dirty backend transitorio por diseno (frontend pregunta desde scene log).
- **Merge**: PR #243 squash `645ccc4` en `origin/main`; CI 12/12 pass (incl. gate TASK-28 dedicado).
