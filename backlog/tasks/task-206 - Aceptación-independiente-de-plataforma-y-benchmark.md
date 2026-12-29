---
id: TASK-206
title: Aceptación independiente de plataforma y benchmark
status: Done
assignee: []
created_date: '2026-12-23T20:42:29Z'
updated_date: '2026-12-25T09:19:03Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-188
  - TASK-199
  - TASK-205
priority: high
type: task
ordinal: 206000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Aceptación independiente (re-ejecución adversarial) de la capa R2+demo componible tras las correcciones TASK-203 (runtime standalone) y TASK-204 (cierre de verificación de entorno), y del demostrador técnico TASK-205. NOTA de reconciliación (supervisor): el B16.md del paquete bevy2d-composable-studio.zip traía por error de copia la descripción y los AC de B15 (verificado contra el zip, incluido un 'revisión independiente para B16' autorreferente); este texto restaura el alcance según el título y las dependencias del propio paquete. La aceptación final de la serie C completa corresponde a TASK-233 (fitness), no a esta tarea.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Re-ejecución desde cero del demostrador componible (TASK-205) como auditor independiente: construcción desde proyecto vacío vía SDK/OpenSandbox, WIN y fallo deliberado por escenario, exportación ejecutada y apertura GUI — con comandos y salidas propios, sin fiarse del informe de TASK-205
- [ ] #2 Re-verificación de los 12 criterios del Release Gate R2 tras TASK-203/204 (standalone real vía play-scene, OpenSandbox reproducible, gate PipelineK quick, preview GUI, stamp WASM): veredicto por criterio con evidencia primaria ejecutada en esta sesión
- [ ] #3 Benchmark reproducible actualizado (tiempos de gates focales y del demo) con método declarado; objetivos sin baseline versionado se reportan como no verificables
- [ ] #4 Informe de aceptación versionado con veredicto global aceptado/no aceptado y discrepancias frente a TASK-202/205; cero PASS por inventario
<!-- AC:END -->
