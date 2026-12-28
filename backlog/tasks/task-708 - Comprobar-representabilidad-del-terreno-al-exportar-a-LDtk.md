---
id: TASK-708
title: Comprobar representabilidad del terreno al exportar a LDtk
status: To Do
assignee: []
created_date: '2026-12-28T21:42:44Z'
labels:
  - r26
  - r26-b04
  - maps
dependencies:
  - TASK-696
priority: high
ordinal: 708000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b04 · P0 · fuentes: PILOTO-MAPAS
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Tiled→LDtk puede exportar IntGrid vacío pese a terreno pintado. El contrato de no pérdida debe fallar cerrado.

Propietario funcional: maps. Alcance candidato: crates/editor-model/src/world_studio.rs, crates/editor-model/tests/world_studio.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-39, TASK-564.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/world_studio.rs#L2269
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-model/src/world_studio.rs#L2685

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- cargo test -p editor-model --test world_studio
- Contrato de import/export de World Studio en editor-bevy, si afecta ruta pública.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Validar celdas frente a terreno derivado con derive_wang_tiles antes de escribir; UnsupportedFormat si se perdería terreno.
- [ ] #2 Probar ficha Tiled única, edición manual sobre derivado y caso LDtk representable que conserva celdas.
- [ ] #3 Medir memoria/tiempo para mapa grande representativo por la comprobación añadida.
<!-- AC:END -->
