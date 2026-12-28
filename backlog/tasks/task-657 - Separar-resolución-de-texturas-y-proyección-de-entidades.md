---
id: TASK-657
title: Separar resolución de texturas y proyección de entidades
status: To Do
assignee: []
created_date: '2026-12-28T09:37:13Z'
labels:
  - preview
  - r24
  - r24-08b
dependencies:
  - TASK-656
priority: medium
ordinal: 657000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-08b · La lectura de bytes, el perfil y la creación de sprites conviven en Preview.
Mover el resolvedor y la caché existentes tras un módulo privado compartido por entidades e instancias. Mantener el registro extraído y el orden de sistemas.
Antecedentes TASK-63
Base 1245cc5 · crates/editor-bevy/src/preview_runtime.rs:789
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Una imagen compartida usa un único handle y se vuelve a resolver al invalidarla.
- [ ] #2 PNG inválido conserva el reemplazo magenta y el diagnóstico sin alterar la escena.
<!-- AC:END -->
