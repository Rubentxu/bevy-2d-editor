---
id: TASK-273
title: Reconciliación de evidencias y cierre con garantías
status: Done
assignee: []
created_date: '2026-12-24T13:56:00Z'
updated_date: '2026-12-25T09:19:29Z'
labels:
  - agent-first
  - creative-composition
  - functional-consolidation
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies: []
priority: high
type: task
ordinal: 273000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Recuperar y vincular la evidencia primaria de los criterios de aceptación de R3 y Creative Composition (73 AC hoy sin marcar) o declarar NOT_RUN por criterio, y corregir el mecanismo de cierre en Backlog.md para que Done exija AC verificados con evidencia vigente sin repetir suites ya verdes. Anclas: docs/agent-first-r3-acceptance.md, docs/agent-first-r3-evidence.md, docs/agent-first-pg11-acceptance.md. Sucesora: TASK-257, TASK-261 (Done, no reabrir). Reutilizar core, Bevy y servicios existentes; sin motores, registros ni SDK paralelos; PipelineK local, sin GitHub Actions. Livingstone aplazado. [Creada desde la auditoría técnica Creative Composition (2026-12-24, commit 5dfe6ee); reconciliada vía CLI oficial contra el backlog vigente sin reabrir Done.]
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Tabla por criterio (73) con evidencia vigente enlazada o NOT_RUN explícito; ningún AC se marca sin comando/artefacto que lo respalde.
- [x] #2 El procedimiento de cierre queda documentado en el repo y aplicado a estas tareas sin reabrir Done.
<!-- AC:END -->
