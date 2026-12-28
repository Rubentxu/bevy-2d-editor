---
id: TASK-731
title: Aislar capacidades World y Tileset de la fachada editor-bevy
status: To Do
assignee: []
created_date: '2026-12-28T21:47:02Z'
labels:
  - r26
  - r26-b32
  - rust-facade
dependencies:
  - TASK-719
  - TASK-712
  - TASK-725
priority: medium
ordinal: 731000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b32 · P1 · fuentes: R26-08
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El root también actúa como controlador World y Tileset; extraer casos de uso sin replicar modelo.

Propietario funcional: rust-facade. Alcance candidato: crates/editor-bevy/src/lib.rs, crates/editor-bevy/src/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-564, TASK-682.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L4327
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-bevy/src/lib.rs#L4859

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- cargo test -p editor-bevy --test world_studio_command; WASM/CLI afectados.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 API pública y autoridad World/TileSet conservadas; fachada delega, no orquesta reglas de dominio.
- [ ] #2 Crear/editar/conectar/cargar y pintar/reabrir terrain representable sin regresión, incluidos rechazos de B03-B05.
- [ ] #3 Inventario y paridad por rutas existentes, sin otro servicio universal.
<!-- AC:END -->
