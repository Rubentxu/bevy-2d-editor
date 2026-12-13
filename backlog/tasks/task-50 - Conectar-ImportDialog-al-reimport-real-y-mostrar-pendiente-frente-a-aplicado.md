---
id: TASK-50
title: Conectar ImportDialog al reimport real y mostrar pendiente frente a aplicado
status: In Progress
assignee: []
created_date: '2026-12-12T23:24:15Z'
updated_date: '2026-12-13T02:28:42Z'
labels: []
dependencies:
  - TASK-49
references:
  - frontend/src/components/ImportDialog.tsx#handleReimport
ordinal: 50000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
El botón Reimport usa la API correcta; los estados queued, applied, no-op y error son distintos en la interfaz.

## Evidencia real requerida
Playwright abrir diálogo real: import inicial, cambiar fuente, reimport, conflicto y reload; asserts de pending/asset y no fake success.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- frontend/src/components/ImportDialog.tsx#handleReimport

Clave de migración: A03 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El componente conserva la File seleccionada en un ref propio sin document.querySelector global.
- [ ] #2 Reimport llama reimportExternalSource(sourceUri) y nunca importExternalSource con bytes vacíos.
- [ ] #3 Success solo aparece tras aplicar; Queued enlaza con ChangeWorkbench; UAT de importación y reimportación sobre navegador real.
<!-- AC:END -->
