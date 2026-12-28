---
id: TASK-719
title: Distinguir GID global de índice local de ficha y validar rango
status: Done
assignee: []
created_date: '2026-12-28T21:44:47Z'
updated_date: '2026-12-28T22:14:59Z'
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
- [x] #1 Validación de rango antes de flags/firstgid; GID 0 vacío, firstgid=1 índice local 0, valor fuera de u32 rechazado.
- [x] #2 Tipo o constructor mínimo distingue GID e índice, mantiene wire y errores existentes.
- [x] #3 Corpus representable e inválido pasa; no migrar todos los IDs por rutina.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit f50e825 (verificado por supervisor: TiledGid/LocalTileIndex presentes, 2 ficheros). gid fuera de rango u32 rechazado antes que flags/firstgid (antes entraba truncado en silencio); exportación con checked_add nombra la celda en vez de desbordar. Wire, derive_wang_tiles y comparación de TASK-708 intactos. Evidencia: RED reproducido pre-fix (Ok local 0; attempt to add with overflow); final world_studio 25 passed (21 previos incl. TASK-696/708 + 4 nuevos) vía bld. Gates Quick/Contracts NOT_RUN (focal acotada). Cadena de mapas R26 completa: TASK-696, TASK-708, TASK-719.
<!-- SECTION:FINAL_SUMMARY:END -->
