---
id: TASK-49
title: Hacer que reimport aplique cambios reales o rechace auto-applied
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:12Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies: []
references:
  - crates/editor-application/src/reimport.rs#build_change_set_from_diff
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
- [ ] #1 Un cambio real en un LDtk/Aseprite/Tiled produce ops editables y comprobables; o rechaza Unsupported explícitamente.
- [ ] #2 Nunca se devuelve status auto-applied si no se ha aplicado ni persistido un recurso.
- [ ] #3 En caso de conflicto; no altera assets previos y exige revisión; sidecar se actualiza al commit real.
<!-- AC:END -->
