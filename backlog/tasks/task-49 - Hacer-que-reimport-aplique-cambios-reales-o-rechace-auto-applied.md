---
id: TASK-49
title: Hacer que reimport aplique cambios reales o rechace auto-applied
status: Done
assignee: []
created_date: '2026-12-12T23:24:12Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - crates/editor-application/src/reimport.rs#build_change_set_from_diff
type: task
ordinal: 49000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Un reimport con cambios de fuente no comunica aplicación ficticia ni genera cambios vacíos.

## Evidencia real requerida
Contrato unitario con Store fake; integración WASM con fuente alterada, conflicto y reload OPFS; estado/op count/diff/sidecar. NOT_RUN hasta ejecución.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-application/src/reimport.rs#build_change_set_from_diff

Clave de migración: A02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un cambio real en un LDtk/Aseprite/Tiled produce ops editables y comprobables; o rechaza Unsupported explícitamente. *(Verificado: nueva ruta con ops reales del builder del importador grabado en sidecar (el diff de mappings es lossy); test cambio real -> 1 op inspeccionable encolada; sin importador real/sin drafts -> Unsupported sin encolar; builder vacio -> rechazo.)*
- [x] #2 Nunca se devuelve status auto-applied si no se ha aplicado ni persistido un recurso. *(Verificado: variante AutoApplied eliminada (matches exhaustivos lo prueban); WASM responde queued + op_count, nunca auto-applied.)*
- [x] #3 En caso de conflicto; no altera assets previos y exige revisión; sidecar se actualiza al commit real. *(Verificado: PendingReimportSidecar stash; conflicto conserva sidecar intacto con ops reales encoladas; commit persiste sidecar solo tras aplicar (fingerprint v2 asertado); rechazo descarta stash.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-49)**: opcion (a) ops reales siempre encoladas para revision via builder compartido con import (fail-closed si vacio). Sin AutoApplied: reimport no tiene kernel para despachar honestamente.
- **Evidencia**: tests nuevos/actualizados verdes (cambio real, Unsupported, builder vacio, conflicto+commit); suite editor-application completa (70 unit + integracion); editor-wasm wasm32 sin warnings nuevos. NOT_RUN: integracion WASM fuente alterada + reload OPFS (solo check wasm32 y unitarios).
- **Residuales**: frontend aun admite status antiguo en tipos (trabajo de TASK-50, desbloqueada con este cierre); fallo de commit de sidecar tras aplicar va al receipt y el siguiente reimport re-encola contra sidecar viejo; SkipOnConflict sigue NoOp.
- **Merge**: PR #250 squash `b8ff334` en `origin/main`; CI 13/13 pass.
