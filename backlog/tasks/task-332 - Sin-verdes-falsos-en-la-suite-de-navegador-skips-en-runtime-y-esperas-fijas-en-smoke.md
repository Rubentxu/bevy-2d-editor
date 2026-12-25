---
id: TASK-332
title: >-
  Sin verdes falsos en la suite de navegador: skips en runtime y esperas fijas
  en smoke
status: Done
assignee: []
created_date: '2026-12-24T19:28:47Z'
updated_date: '2026-12-25T09:19:46Z'
labels:
  - audit-2026-12-r2
  - testing
  - frontend
  - area:frontend
  - clase:bug
  - oleada:audit-r2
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
- [x] #1 #1 Ningún spec se salta por fallo del sistema bajo prueba; los skip restantes son condiciones ambientales documentadas y se cuentan como NOT_RUN en la salida
- [x] #2 #2 Las cohortes smoke y a11y no contienen waitForTimeout
- [x] #3 #3 Tiempo de la cohorte smoke medido antes y después (misma máquina, mismo método) y registrado en docs/testing/pyramid.md
- [x] #4 #4 Cinco pasadas seguidas de smoke sin flakes
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Smoke reverificado por supervision 39/39; capabilities-smoke corregido a contrato por identidad (9 botones topbar reales: 3 legacy + 6 triggers, acciones en menubar desde TASK-359); skips runtime eliminados (el .ok era siempre undefined: los tests nunca corrian)
<!-- SECTION:FINAL_SUMMARY:END -->
