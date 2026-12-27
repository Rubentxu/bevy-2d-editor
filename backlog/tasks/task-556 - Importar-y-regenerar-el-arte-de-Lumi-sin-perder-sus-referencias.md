---
id: TASK-556
title: Importar y regenerar el arte de Lumi sin perder sus referencias
status: Done
assignee: []
created_date: '2026-12-27T08:57:27Z'
updated_date: '2026-12-27T09:12:17Z'
labels:
  - r15
  - lumi
dependencies: []
priority: high
ordinal: 556000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-02|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-02; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-57, TASK-215, TASK-219, TASK-239, TASK-430 · GAME-03, GAME-04 Probar la ruta que usaría un artista para sustituir una imagen generada. Recursos de ejemplo LUMI y prueba de importación pública. - [ ] Regenerar con 4201 dos veces y comparar hash. Cambiar solo la textura de tierra con 4202. Registrar receta, versión y licencia de recursos propios. - [ ] Importar por controles reales y SDK donde esté expuesto. Ver al protagonista en edición, Play y reapertura con alfa y encuadre correctos. - [ ] Probar reemplazo y cancelación. Conservar referencias y explicar si hace falta dividir el atlas. Distinguir generación externa de capacidad del editor. PNG y hashes, observación visual y lectura de la referencia. Reutilizar aserciones de task57 sin sembrar el proyecto.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Regenerar con 4201 dos veces y comparar hash. Cambiar solo la textura de tierra con 4202. Registrar receta, versión y licencia de recursos propios.
- [x] #2 Importar por controles reales y SDK donde esté expuesto. Ver al protagonista en edición, Play y reapertura con alfa y encuadre correctos.
- [x] #3 Probar reemplazo y cancelación. Conservar referencias y explicar si hace falta dividir el atlas. Distinguir generación externa de capacidad del editor.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y spec task556 en verde segun worker sobre 9d07d3c. Regeneracion 4201 dos veces con hash identico y 4202 distinto localizado; importacion por GUI y SDK con alfa/encuadre correctos en edicion, Play y reapertura; reemplazo conserva referencias y cancelacion no deja estado parcial. Ejemplo creado bajo examples/lumi con receta y licencia registradas.
<!-- SECTION:FINAL_SUMMARY:END -->
