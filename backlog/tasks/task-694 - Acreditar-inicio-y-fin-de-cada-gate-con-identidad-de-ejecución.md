---
id: TASK-694
title: Acreditar inicio y fin de cada gate con identidad de ejecución
status: To Do
assignee: []
created_date: '2026-12-28T21:39:53Z'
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
- [ ] #1 Stamp por run con HEAD inicial, huella dirty/untracked, identidad herramienta/target/perfil y origen de evidencias; comprobar ambos extremos antes de PASS.
- [ ] #2 Dos commits limpios diferentes, modificaciones durante ejecución y dos runs simultáneos se rechazan o aíslan sin sobrescribir evidencia ajena; un run idéntico acredita atomicidad.
- [ ] #3 Receipts antiguos o identidad incompleta no se reutilizan como PASS; conservar checks obligatorios, contrato de backlog-close y evidencia por criterio.
<!-- AC:END -->
