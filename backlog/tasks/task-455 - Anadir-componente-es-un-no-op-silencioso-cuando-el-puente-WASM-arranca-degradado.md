---
id: TASK-455
title: >-
  Anadir componente es un no-op silencioso cuando el puente WASM arranca
  degradado
status: In Progress
assignee: []
created_date: '2026-12-26T00:56:41Z'
updated_date: '2026-12-26T02:44:42Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: medium
type: bug
ordinal: 455000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-25, toma v04): con el arranque degradado (get_logic_graph con errores de polling en bucle), pulsar Add Component no anada nada y no muestra error: automatizacion satisfactoria sin efecto real. Debe bloquear la accion con error visible o reintentar el puente; nunca fingir exito. Registro E-014.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Con puente degradado, Add Component muestra error explicito y no muta el documento
- [ ] #2 Recuperado el puente, la misma accion funciona sin recargar
<!-- AC:END -->
