---
id: DRAFT-8
title: Evaluar publicación incremental sin credenciales ni subidas
status: Draft
assignee: []
created_date: '2026-12-29T10:46:10Z'
labels:
  - estudios-2d
  - investigación
  - agent-first
dependencies: []
references:
  - crates/editor-application/src/doctor/game_build.rs
priority: low
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Analizar butler y SteamPipe después de tener un paquete reproducible.

Reutilizar TASK-582, TASK-586. Punto de entrada en crates/editor-application/src/doctor/game_build.rs.

Hipótesis pendiente de contraste. Resolver antes de comprometer una interfaz o un formato.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar dos artefactos locales donde cambia un único recurso.
- [ ] #2 Medir diferencias, identidad, bytes y coste frente a regeneración completa.
- [ ] #3 Separar exportar y publicar. El ejercicio termina en local y documenta autorizaciones requeridas.
<!-- AC:END -->
