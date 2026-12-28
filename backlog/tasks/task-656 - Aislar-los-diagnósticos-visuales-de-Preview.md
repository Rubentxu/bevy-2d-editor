---
id: TASK-656
title: Aislar los diagnósticos visuales de Preview
status: To Do
assignee: []
created_date: '2026-12-28T09:37:04Z'
labels:
  - preview
  - r24
  - r24-08a
dependencies: []
priority: medium
ordinal: 656000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-08a · La misma unidad registra fallos, gestiona invalidaciones y publica datos al puente.
Extraer el registro de diagnósticos de imágenes y perfiles en un módulo interno. Conservar publicación y firmas de consulta.
Antecedentes TASK-63
Base 1245cc5 · crates/editor-bevy/src/preview_runtime.rs:254
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Dos fallos de la misma imagen producen el mismo diagnóstico deduplicado que hoy.
- [ ] #2 Corregir una imagen elimina solo su aviso y mantiene los avisos ajenos.
<!-- AC:END -->
