---
id: TASK-705
title: Compartir interpretación BSN manteniendo emisores y pérdidas explícitas
status: Done
assignee: []
created_date: '2026-12-28T21:42:06Z'
updated_date: '2026-12-28T22:06:48Z'
labels:
  - r26
  - r26-b38
  - export
dependencies: []
priority: medium
ordinal: 705000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b38 · P1 · fuentes: R26-18, PILOTO-DUP
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Lectura Name/Transform/Sprite repetida; texto preserva desconocidos, Rust fuente pierde con warnings; formatos distintos legítimos.

Propietario funcional: export. Alcance candidato: crates/editor-bevy/src/bsn_export.rs, crates/editor-bevy/src/bsn_codegen.rs, crates/editor-bevy/src/bsn_ir.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-37, TASK-64.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bsn_export.rs#L212
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/bsn_codegen.rs#L283

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Rust bsn_roundtrip_corpus, harness generado y warnings.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Compartir interpretación/proyección tipada sin fusionar emisores o cambiar warnings.
- [x] #2 Corpus roundtrip BSN preserva desconocidos y código Rust generado mantiene subset y compila.
- [x] #3 Comparar golden antes/después, no sustituir exporter por upstream sin verificar disponibilidad.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 97ab57f (verificado en disco por supervisor: bsn_ir/bsn_export/bsn_codegen, project_bsn_component presente). Interpretación tipada compartida Name/Transform/Sprite sin fusionar emisores ni cambiar formatos ni warnings; desconocidos preservados. Evidencia en worktree limpio (árbol compartido roto por WIP ajeno): corpus 12, bsn_codegen 10, golden canónico 4 byte-equal antes/después, --lib bsn 24, harness bsn_ready ignored 3 passed. NOT_RUN en árbol principal declarado. Incluye hunks LocalId->SceneAssetLocalId preexistentes sin commitear.
<!-- SECTION:FINAL_SUMMARY:END -->
