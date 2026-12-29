---
id: DRAFT-7
title: Evaluar diálogo ramificado a partir de una transición real
status: Draft
assignee: []
created_date: '2026-12-29T10:46:10Z'
labels:
  - estudios-2d
  - investigación
  - agent-first
dependencies: []
references:
  - crates/editor-bevy/src/screen_flow.rs
priority: low
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Estudiar ink y Yarn Spinner ante una bifurcación que las pantallas actuales no resuelvan.

Reutilizar TASK-568, TASK-630. Punto de entrada en crates/editor-bevy/src/screen_flow.rs.

Hipótesis pendiente de contraste. Resolver antes de comprometer una interfaz o un formato.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar dos ramas, retorno y guardado con datos del proyecto.
- [ ] #2 Determinar cómo compartir estado y textos con agentes y localización.
- [ ] #3 Descartar si basta ScreenFlowConfig. No comprometer un intérprete paralelo.
<!-- AC:END -->
