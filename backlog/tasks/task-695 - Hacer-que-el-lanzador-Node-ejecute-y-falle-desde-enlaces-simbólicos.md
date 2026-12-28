---
id: TASK-695
title: Hacer que el lanzador Node ejecute y falle desde enlaces simbólicos
status: Done
assignee: []
created_date: '2026-12-28T21:40:10Z'
updated_date: '2026-12-28T21:54:48Z'
labels:
  - r26
  - r26-b02
  - gates
dependencies: []
priority: high
ordinal: 695000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b02 · P0 · fuentes: PILOTO-NODE
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Piloto previo: invocar por symlink con perfil inválido retornó 0 sin ejecutar. La corrección prototipo requiere compatibilidad Node.

Propietario funcional: gates. Alcance candidato: tools/pipeline-inventory/node-proofs.mjs, tools/pipeline-inventory/inventory.test.mjs. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-403, TASK-679.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-inventory/node-proofs.mjs#L281

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- node --test tools/pipeline-inventory/inventory.test.mjs
- Ejecutar quick por ambas entradas, resultado de cada prueba; usar evidencia piloto lanzador*.log solo como antecedente.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Entrada directa y por symlink ejecutan exactamente el mismo inventario válido; perfil inválido o ausente no termina PASS.
- [x] #2 Importar como módulo no dispara pruebas; errores de child/esbuild se propagan y el informe distingue ejecución de ausencia.
- [x] #3 Mantener concurrencia configurable TASK-679 y default actual; comprobar Node soportado y 24 según entorno real.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada con commit fe29645. node-proofs.mjs compara entrypoint por realpath (directo y symlink ejecutan lo mismo); perfil inválido/ausente desde symlink ya no termina PASS (verificado por supervisor: symlink --profile nope -> exit 1). Suite focal inventory.test.mjs 105 pass/0 fail (Node 25.9.0) y 10 pass en Node 24.21.0; trío inventory/orphans/budget PASS exit 0. Límite: hermanos con el patrón isMain (budget/inventory ya cubiertos parcialmente por b46/b47 de esta oleada) conservan el bug latente fuera de alcance; receipts PipelineK NOT_RUN, no reclamados.
<!-- SECTION:FINAL_SUMMARY:END -->
