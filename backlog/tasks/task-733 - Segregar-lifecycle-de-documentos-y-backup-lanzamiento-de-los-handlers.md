---
id: TASK-733
title: Segregar lifecycle de documentos y backup/lanzamiento de los handlers
status: Done
assignee: []
created_date: '2026-12-28T21:47:25Z'
updated_date: '2026-12-28T23:38:15Z'
labels:
  - r26
  - r26-b15
  - frontend
dependencies:
  - TASK-720
  - TASK-729
priority: medium
ordinal: 733000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R26 · r26-b15 · P1 · fuentes: R26-11
Base auditada: 581146a89c4f16b18697910793dfb5abb99742d4
Extraer los workflows de navegación, backup y lanzamiento por dueño; BuildExportDialogController ya está cerrado.

Propietario funcional: frontend. Alcance candidato: frontend/src/hooks/useSceneHandlers.ts, frontend/src/hooks/, frontend/src/services/. En el handoff resolver archivos reales y reservar ámbitos compartidos; no es una autorización de escritura.
Antecedentes existentes (no reabrir): TASK-692, TASK-492.
No objetivos: Conservar contratos y comportamiento existentes; no rehacer tareas cerradas.

Evidencia primaria:
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2181
- https://github.com/Rubentxu/bevy-2d-editor/blob/581146a89c4f16b18697910793dfb5abb99742d4/frontend/src/hooks/useSceneHandlers.ts#L2827

Verificación proporcional (resolver selectores/entorno vigentes antes de ejecutar):
- Proofs focales de lifecycle/backup/launch y 2 journeys reales representativos.

Entregar revisión exacta, pruebas ejecutadas y resultado por AC, evidencia de efecto/contrato y límites. NOT_RUN no es PASS. Reutilizar Quick/Contracts/Full obligatorios y receipts válidos en los puntos exigidos. No cerrar con mock si se exige destino real; no repetir suite completa por costumbre.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Hook raíz conserva composición; entradas/salidas pequeñas por workflow, sin otro controlador universal.
- [x] #2 Abrir/guardar/cambiar/restaurar documentos y backup/launch conservan semántica y errores.
- [x] #3 No alterar public props o extraer Build/Export de nuevo; cada extracción deja tests de caracterización.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Cerrada; integrada en main como 4d6c29c (9 ficheros). Tres controladores por workflow (document-lifecycle, project-backup, play-window; patrón BuildExportDialogController); useSceneHandlers 3912->3452 líneas conservando composición y gates TASK-720/729; interfaz SceneHandlers intacta. Evidencia: tsc/eslint/prettier limpios; proofs headless nuevas 46+38+37 aserciones PASS; node-proofs quick 28 PASS; journeys task542 3/3, task523 2/2, task581 1/1 en puertos propios. Preexistentes fuera de alcance: inventory.test.mjs rojo por huérfano override-revert-undo, rustIgnoredUnwired 24>22 y playwright.task697.config.ts sin factory (lo recoge la sucesora de cierre).
<!-- SECTION:FINAL_SUMMARY:END -->
