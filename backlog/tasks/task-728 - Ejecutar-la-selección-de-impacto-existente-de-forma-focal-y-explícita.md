---
id: TASK-728
title: Ejecutar la selección de impacto existente de forma focal y explícita
status: Done
assignee: []
created_date: '2026-12-28T21:46:28Z'
updated_date: '2026-12-28T22:14:14Z'
labels:
  - r26
  - r26-b46
  - gates
dependencies:
  - TASK-694
  - TASK-717
priority: low
ordinal: 728000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b46 · P2 · fuentes: R26-22
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El plan del selector es informativo; permitir ejecución local opt-in sin nuevo scheduler.

Propietario funcional: gates. Alcance candidato: tools/pipeline-inventory/selection.mjs, tools/pipeline-inventory/, pipelines/gates/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-399, TASK-404, TASK-425, TASK-487.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/pipelines/gates/contracts.pipeline.kts#L119
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-inventory/selection.mjs

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Fixtures selección, plan stale, ejecución focal real y contrato del gate.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Comandos de plan validados contra tipo/argv conocido y revisión actual; plan viejo o incertidumbre escalada explícita.
- [x] #2 Cada prueba ejecutada emite resultado y cobertura; no se confunde recomendación con PASS.
- [x] #3 Mantener Quick/Contracts/Full obligatorios y no ejecutar full desatendido por mera incertidumbre.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit 6664f38 (verificado por supervisor: selection.mjs + inventory.test.mjs; tests TASK-728 reproducidos 6 pass/0 fail). Todo plan lleva revision {head,treeKey} y veredicto NOT_RUN (recomendación != PASS); --execute opt-in valida argv conocidos sin shell y frescura de revisión (plan viejo/sin sello/desconocido -> negativa exit 2, cero pasos); full exige --allow-full. Gates intactos. Los 3 fallos de la suite del área verificados preexistentes sin el cambio (árbol compartido sucio). Límite: sin bld en PATH el paso cargo fallaría con error reportado, no oculto.
<!-- SECTION:FINAL_SUMMARY:END -->
