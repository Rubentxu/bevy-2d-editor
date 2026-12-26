---
id: TASK-540
title: >-
  Validar valores del inspector: rangos, no-numericos y nombre vacio con
  feedback inline
status: Done
assignee: []
created_date: '2026-12-26T20:38:28Z'
updated_date: '2026-12-26T21:18:24Z'
labels:
  - ux
  - gui
dependencies: []
priority: high
ordinal: 540000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-1 shots 15-16): scale=-2 y color r=5 se aceptan en silencio; 'abc' vuelve a 0 sin mensaje; renombrar a vacio diverge inspector/jerarquia. ComponentEditor no valida en commit (min/max HTML ignorados en onBlur).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Valores fuera de rango se clampean o rechazan con mensaje inline visible junto al campo
- [x] #2 Entrada no numerica no pierde el valor previo y avisa
- [x] #3 Nombre de entidad vacio revierte al vigente con aviso; jerarquia e inspector nunca divergen
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre bb6e14d (+guard rename en e508f63). Antes: escala -2 y color r=5 aceptados en silencio, 'abc' commiteaba 0, nombre vacio divergia. Ahora: no-numerico conserva previo con mensaje inline aria-describedby, color clampea a [0,1] avisando, escala <=0 rechazada (regla de dominio documentada), nombre vacio revierte. GUI focal verde segun worker. JsonEditor fuera de alcance: declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
