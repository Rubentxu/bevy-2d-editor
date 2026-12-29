---
id: TASK-743
title: Aislar apply-back y deltas observados del runtime
status: Done
assignee: []
created_date: '2026-12-28T21:49:16Z'
updated_date: '2026-12-29T00:04:45Z'
labels:
  - r26
  - r26-b28
  - preview
dependencies:
  - TASK-742
priority: medium
ordinal: 743000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b28 · P1 · fuentes: R26-07
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Captura de baselines y diffs de runtime→editor tiene propiedad distinta de spawn y ejecución.

Propietario funcional: preview. Alcance candidato: crates/editor-bevy/src/preview_runtime.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-653, TASK-435.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L2495
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/preview_runtime.rs#L2585

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests foco/deltas/apply-back existentes; parity de snapshot.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Extraer lectura de baseline/delta y política de elegibilidad sin duplicar changesets ni autoridad de documento.
- [x] #2 Preservar comparación, selección, revisión, Apply Back y diagnóstico de cambios no elegibles.
- [x] #3 Unitarios de diff y recorrido de aplicación de cambio con evidencia.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada como 0e6fb31 (candidato f3e5bb4 de worktree aislado vía índice temporal; merge-tree limpio vs ad5b6ca). Nuevo seam preview_apply_back.rs (patrón #[path] de 738/742) con baselines y deltas observados verbatim; documento solo lectura, sin construir ChangeSets aquí; rutas preview_runtime:: y wasm intactos (check editor-wasm OK). Evidencia: 8 unitarios nuevos, lib editor-bevy 637 passed/1 ignored, integración runtime_delta_wiring/tunable_baselines/apply_back_policy y cohortes semánticas verdes. AC2 focal; E2E GUI de Apply Back NOT_RUN (capa no tocada). Hallazgo preservado sin cambio: delta de campo duplicado si falta el componente entero (conviene ficha propia si se corrige).
<!-- SECTION:FINAL_SUMMARY:END -->
