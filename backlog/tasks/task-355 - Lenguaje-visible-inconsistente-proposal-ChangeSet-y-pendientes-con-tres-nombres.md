---
id: TASK-355
title: >-
  Lenguaje visible inconsistente: proposal, ChangeSet y pendientes con tres
  nombres
status: Done
assignee: []
created_date: '2026-12-24T19:33:49Z'
updated_date: '2026-12-25T09:19:50Z'
labels:
  - ux
  - area:frontend
  - clase:task
  - oleada:ux-mision
  - sin-hito
dependencies: []
priority: low
type: task
ordinal: 355000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
El mismo concepto de aprobación se llama proposal (ProposalCard.tsx:115, AIAssistantPanel.tsx:10), ChangeSet (ChangeWorkbenchPanel.tsx:160) y Pending proposals/Last published (PlaygroundPanel.tsx:364); el dock se llama Tools en aria-label (BottomDock.tsx:120), bottom dock en tooltips y Workbench en el flotante (AppShell.tsx:653) pese a ser pestaña dentro de Tools; y el estado sin guardar se dice de tres formas (StatusBar.tsx:158, ModeContextBar.tsx:180, numero desnudo en MenuBar.tsx:340). Hay que fijar un glosario visible único en las superficies (sin renombrar protocolos) y aplicarlo en esas tres familias.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Las superficies de aprobación usan un unico termino visible para el mismo concepto
- [x] #2 El dock tiene un solo nombre en menu, tooltip, aria-label y flotante
- [x] #3 El estado sin guardar se expresa igual en StatusBar, ModeContextBar y menu
<!-- AC:END -->
