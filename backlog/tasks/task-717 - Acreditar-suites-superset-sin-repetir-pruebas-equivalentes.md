---
id: TASK-717
title: Acreditar suites superset sin repetir pruebas equivalentes
status: To Do
assignee: []
created_date: '2026-12-28T21:44:24Z'
labels:
  - r26
  - r26-b45
  - gates
dependencies:
  - TASK-694
  - TASK-695
priority: medium
ordinal: 717000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b45 · P1 · fuentes: R26-22
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Quick/model lib y Contracts/model lib; editor-application full y gallery_corpus otra vez. Preservar check semántico.

Propietario funcional: gates. Alcance candidato: pipelines/gates/contracts.pipeline.kts, pipelines/ci/quick.pipeline.kts, tools/pipeline-receipts/, tools/pipeline-inventory/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-296, TASK-326, TASK-399, TASK-404, TASK-425, TASK-680.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/pipelines/gates/contracts.pipeline.kts#L147
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/pipelines/gates/contracts.pipeline.kts#L175

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Inventory/receipts tests; Quick + Contracts reales con nueva evidencia.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un check puede acreditar superset solo misma revisión, target/profile/features y lista de pruebas satisfecha; falla no se reutiliza.
- [ ] #2 Gallery mantiene identidad, resultado y vía focal; si no se puede acreditar, ejecutar disjunto/obligatorio.
- [ ] #3 Métricas y receipts por check conservados; Full no reducido ni equivalencia dev/release supuesta.
<!-- AC:END -->
