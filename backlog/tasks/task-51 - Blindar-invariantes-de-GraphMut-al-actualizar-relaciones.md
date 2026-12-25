---
id: TASK-51
title: Blindar invariantes de GraphMut al actualizar relaciones
status: Done
assignee: []
created_date: '2026-12-12T23:24:17Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:enhancement
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - crates/editor-model/src/graph_kernel/scene_asset_dialect.rs#update_edge
type: enhancement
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
- [x] #1 update_edge valida extremos; kind; ciclo y duplicación como add_edge; cambio inválido no muta documento. *(Verificado: validacion por dialecto segun su strictness (Scene Dag: kind Child/extremos/self-loop/dup/ciclo excluyendo el slot; Logic: sin ciclo; World: solo extremos); RED 13 fallos -> GREEN con aserciones de no-mutacion en error.)*
- [x] #2 edge_count/edge/edge_endpoints comparten un contrato explícito cuando coexisten Child y Custom; borrado no deja referencias colgantes. *(Verificado: indice raw unificado read/mut en Scene; edge() acotado en ChangeSet (antes Some siempre); remove_node cascadea todos los kinds; tests de mezcla y borrado verdes.)*
- [x] #3 update_node devuelve Unsupported claro; definir y probar si la jerarquía exige un solo padre. *(Verificado: variante Unsupported{operation} en Scene; jerarquia definida como DAG con test multi-padre — imponer arbol exigiria variante nueva de contrato, fuera de alcance.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-51)**: contrato explicito por dialecto segun su strictness, reutilizando validaciones de add_edge (TASK-35) via helpers por dialecto.
- **Evidencia**: graph_mut_contracts 32 passed (21 nuevos TASK-51); editor-model completo verde (lib 407); fmt limpio; editor-bevy compila. CI 13/13 en PR #252 (flake F7 ajeno en primer intento, verde en rerun).
- **Residuales**: rename via update_node en Logic/World deja referencias por id colgantes (preexistente, documentado y caracterizado); documentos corruptos con ids duplicados no reparados (last-wins como add_edge); EndpointMismatch puede reportar endpoints del slot actual si el payload es ghost.
- **Merge**: PR #252 squash `66df897` en `origin/main`; CI 13/13 pass.
