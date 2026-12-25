---
id: TASK-182
title: Kit Platformer instalable y DSL extensible
status: Done
assignee: []
created_date: '2026-12-23T14:40:57Z'
updated_date: '2026-12-25T09:19:25Z'
labels:
  - agent-first
  - delivery:core
  - area:rust
  - clase:task
  - oleada:agent-first
  - sin-hito
dependencies:
  - TASK-175
  - TASK-181
priority: medium
type: task
ordinal: 182000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: Reusar registro de extensiones y recetas; manifest versionado, dependencias, permisos, funciones TS y assets; GUI opcional.
Anclajes: editor-application/src/extension.rs; extension/builtins.
Reconciliar antes de crear: TASK-55, TASK-149, TASK-159. No duplicar alcance vigente; no reabrir Done. Un worker, una tarea; validar revisión y autoridad antes de escribir.

Integración (2026-12-23): propuesta A12 de bevy2d-agent-first-backlog.zip (proposals/A12.md, intake.json). La clave A12 es provisional; el ID válido es el asignado por Backlog.md. Reconciliación con el tablero al integrar: las tareas referenciadas figuran Done y no se reabren; esta tarea las evoluciona o sucede. No se ha compilado ni ejecutado nada al crear esta ficha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Instalar kit local autorizado, crear demo con DSL especializado, desinstalar sin corromper proyecto; incompatibilidad rechazada.
- [x] #2 Registrar evidencia primaria con commit, comando, resultado PASS/FAIL/NOT_RUN y límites; verificar destino autorizado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Kits instalables sobre el registro de extensiones existente (sin registro paralelo): manifest versionado (format_version, id, version, required_domain_version, dependencias, capabilities/permissions reutilizados del modelo, contenido DSL/recetas/assets confinados) mapeado a ExtensionManifest, registrado en ExtensionRegistry y persistido en el store como kits/<id>.kit.json; CLI kit-install/list/uninstall y SDK TS installKit/listKits/uninstallKit con errores incompatible_kit/permission_denied. Compatibilidad y dependencias se validan antes de mutar, con escritura atomica y rollback. Kit Platformer en kits/platformer/: DSL tipado sobre builders TASK-174 (playerController/enemyPatrol/platform/pickup/demo) con componentes y defaults reales de sus schemas, assets copiados de platformer-minimal. Evidencia reejecutada por el supervisor con bld: extension::kit PASS 10/10 (rechazos sin estado parcial, dependencia satisfecha tras instalar base, desinstalar dejando escena valida, check_permission, paths confinados, manifest real valido); extension 19 y scene_cli 5 sin regresion; demo node PASS 16 checks (worker). Commit dab9897 en main local, sin push. Limites declarados: sin registro remoto/marketplace/GUI; compatibilidad exacta v1; instalar no copia assets al proyecto; las funciones TS del kit corren en proceso con el host (guarda para codigo honesto, NO sandbox de terceros).
<!-- SECTION:FINAL_SUMMARY:END -->
