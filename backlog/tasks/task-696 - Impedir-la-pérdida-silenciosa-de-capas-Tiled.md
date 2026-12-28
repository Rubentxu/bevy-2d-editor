---
id: TASK-696
title: Impedir la pérdida silenciosa de capas Tiled
status: Done
assignee: []
created_date: '2026-12-28T21:40:23Z'
updated_date: '2026-12-28T21:58:28Z'
labels:
  - r26
  - r26-b03
  - maps
dependencies: []
priority: high
ordinal: 696000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b03 · P0 · fuentes: PILOTO-MAPAS
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Piloto: dos capas se pisan en una cuadrícula; el resultado cambia con su orden. El modelo actual solo representa una capa.

Propietario funcional: maps. Alcance candidato: crates/editor-model/src/world_studio.rs, crates/editor-model/tests/world_studio.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-39, TASK-564.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/world_studio.rs#L2108
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/world_studio.rs#L2161

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- cargo test -p editor-model --test world_studio
- Caracterización de pruebas/bevy-rust.rs del piloto previo, convertir expectativas defectuosas en aceptación.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Segunda capa no representable produce UnsupportedFormat explícito antes de mutar; jamás importa con pérdida silenciosa.
- [x] #2 Pruebas con dos órdenes, capas disjuntas y una válida; preservar mapa de capa única y sus celdas.
- [x] #3 Todos los casos existentes de world_studio siguen verdes; no añadir multicapa por este incidente.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 2c481e5 (verificado en disco por supervisor: solo world_studio.rs + tests). import_tiled valida cada capa completa antes de pintar; solape con ficha distinta -> UnsupportedFormat nombrando capa y celda, sin pérdida silenciosa; capas disjuntas/vacías/misma ficha se aplanan sin pérdida (semántica documentada). Evidencia: cargo test -p editor-model --test world_studio 17 passed vía bld; rustfmt limpio. Cadena: b04 (TASK-708) export_ldtk y b05 (TASK-719) gid quedan para delegaciones siguientes sobre los mismos archivos.
<!-- SECTION:FINAL_SUMMARY:END -->
