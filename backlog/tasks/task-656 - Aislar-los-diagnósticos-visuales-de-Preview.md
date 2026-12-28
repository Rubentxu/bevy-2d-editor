---
id: TASK-656
title: Aislar los diagnósticos visuales de Preview
status: Done
assignee: []
created_date: '2026-12-28T09:37:04Z'
updated_date: '2026-12-28T10:25:58Z'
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
- [x] #1 Dos fallos de la misma imagen producen el mismo diagnóstico deduplicado que hoy.
- [x] #2 Corregir una imagen elimina solo su aviso y mantiene los avisos ajenos.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Extraído ImageProfileDiagnostics (preview_diagnostics.rs) desde SpriteDiagnostics en preview_runtime.rs sin cambio de comportamiento; firmas públicas y publish_to_session intactos. Evidencia: CARGO_TARGET_DIR=$PWD/target bld rust cargo test -p editor-bevy --lib preview_diagnostics prune preview_warnings published_diagnostics wasm_probes -> 8 passed (supervisor reverificado). Commit ea896d6.
<!-- SECTION:FINAL_SUMMARY:END -->
