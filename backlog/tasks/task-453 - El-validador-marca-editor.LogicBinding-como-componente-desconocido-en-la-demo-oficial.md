---
id: TASK-453
title: >-
  El validador marca editor.LogicBinding como componente desconocido en la demo
  oficial
status: In Progress
assignee: []
created_date: '2026-12-26T00:56:25Z'
updated_date: '2026-12-26T02:35:19Z'
labels:
  - area:frontend
  - clase:bug
  - fuente:curso-qa
dependencies: []
priority: high
type: bug
ordinal: 453000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Evidencia (QA del curso 2026-12-26): al abrir Demo-Plataformas, la pestana Problems acumula 3 warnings: Skipping unknown component 'editor.LogicBinding' on entity ent_... El ejemplo oficial viaja con LogicBindings que el validador de la misma sesion no reconoce; la primera impresion del validador es negativa para un alumno nuevo. Registrar editor.LogicBinding en el esquema del validador o suprimir el aviso para componentes nativos de logica, y revisar el fixture. Registro E-018.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir la demo deja Problems sin warnings de LogicBinding
- [ ] #2 El validador reconoce los componentes nativos de logica en cualquier proyecto
<!-- AC:END -->
