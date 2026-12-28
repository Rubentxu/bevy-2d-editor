---
id: TASK-707
title: Compartir proyección de metadata de generator sin duplicar catálogo
status: To Do
assignee: []
created_date: '2026-12-28T21:42:29Z'
labels:
  - r26
  - r26-b41
  - application
dependencies: []
priority: low
ordinal: 707000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b41 · P2 · fuentes: R26-19
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Las mismas propiedades se proyectan en dos rutas; riesgo deriva de budget, grants y esquema.

Propietario funcional: application. Alcance candidato: crates/editor-application/src/extension/generator.rs, crates/editor-application/src/playground_graphic.rs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): ninguno específico.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/extension/generator.rs#L1714
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/crates/editor-application/src/playground_graphic.rs#L592

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Tests generators/playground_graphic y snapshot metadata.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Constructor/proyección única para campos comunes, transformaciones propias por caso.
- [ ] #2 Fixtures con versiones, permisos y grants acreditan igualdad de campos; mantener schemas y outputKind.
- [ ] #3 No crear Registry alternativo ni abstracción por cada struct.
<!-- AC:END -->
