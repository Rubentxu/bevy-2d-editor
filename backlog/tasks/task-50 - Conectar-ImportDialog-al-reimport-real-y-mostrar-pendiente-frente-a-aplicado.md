---
id: TASK-50
title: Conectar ImportDialog al reimport real y mostrar pendiente frente a aplicado
status: Done
assignee: []
created_date: '2026-12-12T23:24:15Z'
updated_date: '2026-12-25T09:19:06Z'
labels:
  - area:rust
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-49
references:
  - frontend/src/components/ImportDialog.tsx#handleReimport
type: feature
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
- [x] #1 El componente conserva la File seleccionada en un ref propio sin document.querySelector global. *(Verificado: fileRef propio en ImportDialog; sin querySelector global al fichero.)*
- [x] #2 Reimport llama reimportExternalSource(sourceUri) y nunca importExternalSource con bytes vacíos. *(Verificado: handleReimport real tras estagiar con stageSourceFile (sync de mirror exigido, fallo cerrado); importExternalSource solo en import con bytes reales; verificado en UAT 4/4.)*
- [ ] #3 Success solo aparece tras aplicar; Queued enlaza con ChangeWorkbench; UAT de importación y reimportación sobre navegador real. **PARCIAL**: verificado en UI — la fase success se elimino (aplicado imposible desde el dialogo), queued enlaza al Change Workbench con op_count, conflicto/noop/unsupported con fases propias; UAT 4/4 + vecinos 8/8. **NOT_RUN aplicado+persistencia**: aprobar falla hoy en backend por R1 (ops del importador {local_id,type} vs Command exigiendo entity_id) y R2 (sidecar sin flush a OPFS; tras reload no sidecar found). Ver Residuales.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-50)**: UI veraz sobre el contrato de TASK-49 (queued+op_count); la fase success desaparece del dialogo.
- **Evidencia**: UAT task50-import-reimport 4/4 (import queued sin success, reimport modificado queued, no-op, conflicto preserva sidecar editado); import-dialog + task39-real-import 8/8; tsc/eslint/prettier limpios. Spec @full: evidencia local, no corre en el job rapido de PR (mismo criterio que el resto de @full).
- **Residuales backend verificados (fuera de whitelist, candidatos a tareas propias)**: R1 aprobar falla missing entity_id (ops importador vs Command de aprobacion); R2 sidecar de import sin flush (reload -> sin sidecar); R3 rehydrate_project_store solo en puente DEV (produccion falla cerrado explicito); R4 enlace desde asset-authoring exige cambiar a Scene; R5 refresco de catalogo tras aprobar sin cablear (el dialogo ya no dispara onImported).
- **Merge**: PR #256 squash `2b1877e` en `origin/main`; CI 13/13 pass.
