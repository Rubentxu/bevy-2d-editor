---
id: TASK-372
title: >-
  Revisar en arbol limpio: task95 palette y baseline de keyboard-shortcuts tras
  365/366
status: Done
assignee: []
created_date: '2026-12-24T20:43:05Z'
updated_date: '2026-12-25T09:19:52Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: medium
type: task
ordinal: 372000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Detectado al reverificar TASK-365 sobre el arbol compartido: keyboard-shortcuts.spec.ts falla por diff de screenshot (9239px, baseline anterior a las etiquetas de jerarquia de TASK-366) y task95-command-palette AC1 (la paleta selecciona la entidad en la UI) fallo en una corrida con WIP ajeno presente (TASK-351 en engine-bridge.ts). Hay que reproducir ambos sobre un arbol limpio tras integrar 365/366/351: si task95 es regresion real de la resolucion por nombre de TASK-366, corregirla; si es interferencia de WIP, documentarlo. La baseline de screenshot solo se actualiza tras inspeccionar el diff y confirmar que el cambio visible es el esperado (etiquetas legibles), nunca a ciegas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 task95 AC1 verde en Playwright sobre arbol limpio o regresion corregida con su test
- [x] #2 Baseline de keyboard-shortcuts actualizada solo tras inspeccionar el diff visual
<!-- AC:END -->
