---
id: TASK-694
title: Acreditar inicio y fin de cada gate con identidad de ejecución
status: Done
assignee: []
created_date: '2026-12-28T21:39:53Z'
updated_date: '2026-12-28T22:00:56Z'
labels:
  - r26
  - r26-b01
  - gates
dependencies: []
priority: high
ordinal: 694000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b01 · P0 · fuentes: R26-02
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
El diff vacío no distingue commits limpios; los stamps fijos pueden cruzar runs. El receipt no puede atribuir a HEAD final pruebas del anterior.

Propietario funcional: gates. Alcance candidato: tools/pipeline-receipts/, pipelines/gates/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-390, TASK-402, TASK-645, TASK-680.
No objetivos: No relajar integridad ni inventar otro ledger.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-receipts/capture-start-tree.sh#L26
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-receipts/tree-key.sh#L26
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/tools/pipeline-receipts/record-receipt.sh#L44

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- node --test tools/pipeline-receipts/receipts.test.mjs
- Gate Quick y Contracts reales en worktree aislado, según política; registrar runId y resultado.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Stamp por run con HEAD inicial, huella dirty/untracked, identidad herramienta/target/perfil y origen de evidencias; comprobar ambos extremos antes de PASS.
- [x] #2 Dos commits limpios diferentes, modificaciones durante ejecución y dos runs simultáneos se rechazan o aíslan sin sobrescribir evidencia ajena; un run idéntico acredita atomicidad.
- [x] #3 Receipts antiguos o identidad incompleta no se reutilizan como PASS; conservar checks obligatorios, contrato de backlog-close y evidencia por criterio.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; cambios en commit 3aaebf7 ya en origin/main (índice compartido con TASK-701, contenido íntegro; verificado por supervisor: receipts.test.mjs 12/12 pass reproducido, stamp pipeline-run-stamp/v1 presente). Identidad por run: treeKey incluye HEAD, stamp JSON por run con claim atómico, mint verifica ambos extremos, receipt sin identidad completa nunca PASS. pipelinek validate OK en quick y contracts. Límites declarados: gate Quick real FAIL preexistente ajeno (orphan override-revert-undo.test.ts de TASK-699 pendiente de pin en inventario, lo recoge b47/cierre de oleada); contracts real NOT_RUN; run crasheado bloquea su stamp hasta TTL.
<!-- SECTION:FINAL_SUMMARY:END -->
