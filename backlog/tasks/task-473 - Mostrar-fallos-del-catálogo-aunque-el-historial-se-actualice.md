---
id: TASK-473
title: Mostrar fallos del catálogo aunque el historial se actualice
status: Done
assignee: []
created_date: '2026-12-26T09:49:29Z'
updated_date: '2026-12-26T10:24:33Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 473000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-E · TASK-340, TASK-435. useSceneAssets.refresh y App. Mantener éxito o error por recurso y consumir el formato normalizado del gateway. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado E y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los seis órdenes de finalización con catálogo fallido y otras dos lecturas válidas producen el mismo diagnóstico
- [x] #2 El panel identifica el recurso, mantiene la última versión correcta y solo borra el aviso cuando se recupera ese recurso
- [x] #3 Una respuesta antigua no sobrescribe la nueva y los refrescos idénticos no fuerzan render extra
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y SCENE-ASSETS-CONTROLLER PASS 64 aserciones sobre c7e86da. Causa: un solo error compartido por las tres lecturas de refresh, cada exito lo borraba (dependia del orden). Ahora controlador por recurso con secuencia propia, diagnostico etiquetado por recurso y recuperacion solo de ese recurso; las seis permutaciones probadas con promesas diferidas. Inyeccion del fallo en navegador no alcanzable por superficie publica (TASK-329): prueba controlada del anexo como sustituto preciso, declarado.
<!-- SECTION:FINAL_SUMMARY:END -->
