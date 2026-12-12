---
id: TASK-53
title: Medir y reducir el refresco continuo de escenas completas
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:23Z'
updated_date: '2026-12-12T23:33:14Z'
labels: []
dependencies: []
references:
  - frontend/src/hooks/useSceneState.ts#useSceneState
ordinal: 53000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Las escenas grandes no se deserializan y reindexan cada 500 ms estando inactivas.

## Evidencia real requerida
Probe navegador 10k: WASM calls/bytes y tiempo 10s idle; test de invalidación y eventos perdidos + una interacción real.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/hooks/useSceneState.ts#useSceneState

Clave de migración: A05 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar mediciones con 100 y 10k entidades antes/después: llamadas WASM; bytes; CPU; interacciones.
- [ ] #2 Si la medida justifica cambio; revisión/evento del documento + snapshot solo al cambiar; operaciones externas siguen actualizando vista.
- [ ] #3 Mantener mecanismo de recuperación de eventos perdidos y UAT tras cargar/crear/renombrar/undo.
<!-- AC:END -->
