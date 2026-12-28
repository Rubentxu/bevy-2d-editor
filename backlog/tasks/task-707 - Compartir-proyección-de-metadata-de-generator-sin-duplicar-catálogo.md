---
id: TASK-707
title: Compartir proyección de metadata de generator sin duplicar catálogo
status: Done
assignee: []
created_date: '2026-12-28T21:42:29Z'
updated_date: '2026-12-28T22:04:15Z'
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
- [x] #1 Constructor/proyección única para campos comunes, transformaciones propias por caso.
- [x] #2 Fixtures con versiones, permisos y grants acreditan igualdad de campos; mantener schemas y outputKind.
- [x] #3 No crear Registry alternativo ni abstracción por cada struct.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 394d9c9 (verificado en disco por supervisor: impl From en generator.rs:337, 3 ficheros). Proyección única a GeneratorDescription compartida por ruta nativa y gráfica; transformaciones propias quedan en callers. Evidencia del worker en worktree aislado sobre 480f619 (el árbol principal no compila por WIP ajeno de TASK-703 en scene_cli): description_projection 1 passed, generators 14 passed/5 ignored (OpenSandbox preexistente), playground_graphic 8 passed con igualdad campo a campo nativo<->gráfico. Suite completa editor-application NOT_RUN (focal P2 proporcional).
<!-- SECTION:FINAL_SUMMARY:END -->
