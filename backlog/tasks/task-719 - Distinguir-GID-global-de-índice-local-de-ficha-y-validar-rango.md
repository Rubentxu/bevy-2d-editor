---
id: TASK-719
title: Distinguir GID global de índice local de ficha y validar rango
status: To Do
assignee: []
created_date: '2026-12-28T21:44:47Z'
labels:
  - r26
  - r26-b05
  - maps
dependencies:
  - TASK-708
priority: high
ordinal: 719000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b05 · P0 · fuentes: PILOTO-MAPAS
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El estrechamiento u64 as u32 puede confundir 4.294.967.297 con 1; usar conversión comprobada y vocabulario distinto.

Propietario funcional: maps. Alcance candidato: crates/editor-model/src/world_studio.rs, crates/editor-model/src/tile_layer.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-39, TASK-691.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/world_studio.rs#L2141

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- cargo test -p editor-model --test world_studio

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Validación de rango antes de flags/firstgid; GID 0 vacío, firstgid=1 índice local 0, valor fuera de u32 rechazado.
- [ ] #2 Tipo o constructor mínimo distingue GID e índice, mantiene wire y errores existentes.
- [ ] #3 Corpus representable e inválido pasa; no migrar todos los IDs por rutina.
<!-- AC:END -->
