---
id: TASK-471
title: Conservar el listado de fuentes y detener el sondeo al salir
status: Done
assignee: []
created_date: '2026-12-26T09:49:13Z'
updated_date: '2026-12-26T11:15:26Z'
labels:
  - deuda-tecnica
  - r9-mantenibilidad
  - area:frontend
  - clase:task
  - oleada:r9-mantenibilidad
dependencies: []
priority: medium
type: task
ordinal: 471000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R9-C · TASK-340, TASK-122. useCodeFiles.refresh y efecto de sondeo. services/code-files ya normaliza la respuesta. Evidencia y alcance completo: paquete Bevy-2D-R9-mantenibilidad.zip, plan.md apartado C y anexos del area.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un listado vacío válido se distingue de un fallo con texto source. Mostrar el último listado conocido con indicación de error y recuperar después
- [x] #2 Con reloj controlado, ocultar o desmontar durante la lectura deja cero temporizadores. Volver inicia una sola lectura
- [x] #3 Crear o borrar mantiene la actualización inmediata. Si coincide con un refresco en vuelo se conserva la última invalidación sin consultas simultáneas
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 y CODE-FILE-LIST-CONTROLLER PASS 86 aserciones sobre 30f7983 (worker: GUI focal 3 passed). Causa: refresh clasificaba el error por texto ('source' -> carpeta vacia) y el sondeo sobrevivio a ocultar/desmontar con temporizadores inmortales. Ahora controlador por recurso con generacion cancelable, invalidacion trailing sin consultas simultaneas y ultimo listado conocido con aviso. Flake de entorno en spec 470 reproducido tambien sin el cambio: declarado, no regresion.
<!-- SECTION:FINAL_SUMMARY:END -->
