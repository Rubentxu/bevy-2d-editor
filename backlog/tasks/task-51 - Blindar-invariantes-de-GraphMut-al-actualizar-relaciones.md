---
id: TASK-51
title: Blindar invariantes de GraphMut al actualizar relaciones
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:17Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies: []
references:
  - crates/editor-model/src/graph_kernel/scene_asset_dialect.rs#update_edge
ordinal: 51000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El dialecto mutable no admite topologías imposibles, no devuelve índices incoherentes ni errors falsos.

## Evidencia real requerida
Tests Rust de update_edge ciclo, duplicado, payload desalineado, mezcla Custom/Child y remove_node; property test opcional si añade valor.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-model/src/graph_kernel/scene_asset_dialect.rs#update_edge

Clave de migración: A04 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 update_edge valida extremos; kind; ciclo y duplicación como add_edge; cambio inválido no muta documento.
- [ ] #2 edge_count/edge/edge_endpoints comparten un contrato explícito cuando coexisten Child y Custom; borrado no deja referencias colgantes.
- [ ] #3 update_node devuelve Unsupported claro; definir y probar si la jerarquía exige un solo padre.
<!-- AC:END -->
