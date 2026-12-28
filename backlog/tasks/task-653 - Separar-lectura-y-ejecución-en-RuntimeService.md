---
id: TASK-653
title: Separar lectura y ejecución en RuntimeService
status: To Do
assignee: []
created_date: '2026-12-28T09:36:35Z'
labels:
  - r24
  - r24-12
  - sesion
dependencies:
  - TASK-652
priority: medium
ordinal: 653000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-12 · runtime_inspect solicita acceso mutable a la sesión para producir un snapshot de lectura.
Extraer una consulta de solo lectura y conservar en el despachador las métricas de transporte. Encauzar las mutaciones por la vía tipada sin duplicar sesiones ni introducir traits genéricos.
Antecedentes TASK-627
Base 1245cc5 · crates/editor-bevy/src/runtime_service.rs:804
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dos inspecciones observan los mismos inputs, tick y revisión con la contabilidad de llamadas prevista.
- [ ] #2 Un identificador desconocido mantiene el diagnóstico existente y no crea sesión.
<!-- AC:END -->
