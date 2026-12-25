---
id: TASK-37
title: Roundtrip BSN y formato editor con corpus de compatibilidad
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-8
dependencies: []
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H8.01
type: task
ordinal: 37000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un proyecto real no pierde semántica al importar/exportar entre editor y BSN.

## Evidencia real requerida
Rust golden corpus BSN con roundtrip y Playwright import/export de recurso real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-bevy/src/bsn_ir.rs#BsnIr

Clave de migración: H8.01 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Corpus incluye SceneAsset; overrides; componentes desconocidos y relaciones; resultados comparados semánticamente. *(Verificado: `crates/editor-bevy/tests/bsn_roundtrip_corpus.rs` 12 tests con helper semantico (nunca igualdad de bytes) — full-scene profundidad 3, desconocidos x2, overrides (probado que se pierden con layers), relaciones profundas.)*
- [x] #2 El adapter BSN aísla diferencias Bevy 0.19 y anota limitaciones conocidas como resultado; no suposiciones. *(Verificado: diferencias aisladas en bsn_export/bsn_import con mapa de conversion documentado en docs de modulo; cada fila lossy tiene caso de corpus que aserta el comportamiento documentado.)*
- [x] #3 Reexport no descarta campos desconocidos en formatos editor que deban preservarse. *(Verificado: desconocidos passthrough opaco verbatim; extension_data preservado en JSON (flatten pineado) y en BSN (carriers sinteticos solo si no vacio); falsacion con el emit viejo -> 2 tests rojos. Playwright import/export/reimport 1 passed.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-37)**: BSN es un formato propio del editor (no la serializacion nativa de Bevy, aun placeholder). La sonda pre-fix probo rotura mayor: el texto exportado ni re-parseaba con desconocidos presentes, struct-literals inparseables, nietos perdidos. Corregido minimamente en el adapter (bsn_export/bsn_import/bsn_ir), sin tocar editor-model ni bindings.
- **Evidencia**: corpus 12 passed; lib bsn 20; codegen 7+4; scene_asset_roundtrip 5; adapter_contract 17; Playwright bsn-roundtrip 1 passed (@domain, cableado a CI por el supervisor).
- **Residuales declarados**: perdidas documentadas (asset_id/role/version, metadata/exposed/layers+overrides, Custom/field_path/huerfanos, Visible/Locked); limites de precision/escape; bsn_codegen sigue lossy por diseno. Fallo preexistente ajeno: bsn-import.spec.ts 3/3 en beforeEach (welcome overlay) — follow-up.
- **Merge**: PR #230 squash `bc8ec4a` en `origin/main`; CI 12/12 pass.
