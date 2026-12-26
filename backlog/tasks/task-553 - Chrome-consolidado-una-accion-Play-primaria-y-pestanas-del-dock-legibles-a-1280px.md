---
id: TASK-553
title: >-
  Chrome consolidado: una accion Play primaria y pestanas del dock legibles a
  1280px
status: Done
assignee: []
created_date: '2026-12-26T20:40:20Z'
updated_date: '2026-12-26T22:18:09Z'
labels:
  - ux
  - gui
dependencies: []
priority: low
ordinal: 553000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Auditoria UX (/tmp/ux-audit-2 shots 01/20): dos 'Play' visibles a la vez (menubar+barra), dos sistemas de tabs conviviendo; la tira inferior se corta a 1280 ('Playg' pegado a Move, 'nsole' con Playground activo) ocultando Playground/Gallery.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Una sola accion primaria Play visible por contexto
- [x] #2 Todas las pestanas del dock se leen completas o la tira hace scroll alcanzable a 1280px
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre aacd6af. Habia dos Play visibles a la vez y la tira del dock se cortaba a 1280 ocultando Playground/Gallery. Ahora una sola accion Play primaria por contexto (localizable y operable) y pestanas del dock legibles/scroll alcanzable. Spec 1280/800 segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
