---
id: TASK-657
title: Separar resolución de texturas y proyección de entidades
status: Done
assignee: []
created_date: '2026-12-28T09:37:13Z'
updated_date: '2026-12-28T10:41:31Z'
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
- [x] #1 Una imagen compartida usa un único handle y se vuelve a resolver al invalidarla.
- [x] #2 PNG inválido conserva el reemplazo magenta y el diagnóstico sin alterar la escena.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
SpriteImageCache, lectura de bytes/perfil, decode PNG y resolve_sprite_image extraídos a preview_texture_resolution.rs (privado, pub(super)); proyección y orden de sistemas intactos; registro de diagnósticos de 656 sin tocar. Evidencia: cargo test -p editor-bevy --lib preview -> 77 passed (supervisor reverificado). Commit en esta oleada.
<!-- SECTION:FINAL_SUMMARY:END -->
