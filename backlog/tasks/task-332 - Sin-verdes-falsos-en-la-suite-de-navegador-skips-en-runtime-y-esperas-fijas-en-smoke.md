---
id: TASK-332
title: >-
  Sin verdes falsos en la suite de navegador: skips en runtime y esperas fijas
  en smoke
status: In Progress
assignee: []
created_date: '2026-12-24T19:28:47Z'
updated_date: '2026-12-25T01:42:15Z'
labels:
  - audit-2026-12-r2
  - testing
  - frontend
milestone: m-12
dependencies: []
references:
  - frontend/tests/code-editor.spec.ts
priority: high
type: bug
ordinal: 332000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
frontend/tests/code-editor.spec.ts:135-137, 171 y 204 hace if (!result.ok) { test.skip(); return; }: si el WASM no arranca el spec se salta y la cohorte sigue verde. En total hay 11 test.skip o fixme. Además hay 494 waitForTimeout( en 105 specs, que suman 325 s de espera fija por pasada: lentitud y flakiness. Las esperas de señal ya existen (waitForEditorReady, window.__editorTest__).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 #1 Ningún spec se salta por fallo del sistema bajo prueba; los skip restantes son condiciones ambientales documentadas y se cuentan como NOT_RUN en la salida
- [ ] #2 #2 Las cohortes smoke y a11y no contienen waitForTimeout
- [ ] #3 #3 Tiempo de la cohorte smoke medido antes y después (misma máquina, mismo método) y registrado en docs/testing/pyramid.md
- [ ] #4 #4 Cinco pasadas seguidas de smoke sin flakes
<!-- AC:END -->
