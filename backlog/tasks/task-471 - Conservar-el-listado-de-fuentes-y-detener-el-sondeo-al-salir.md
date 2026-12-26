---
id: TASK-471
title: Conservar el listado de fuentes y detener el sondeo al salir
status: In Progress
assignee: []
created_date: '2026-12-26T09:49:13Z'
updated_date: '2026-12-26T10:29:14Z'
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
- [ ] #1 Un listado vacío válido se distingue de un fallo con texto source. Mostrar el último listado conocido con indicación de error y recuperar después
- [ ] #2 Con reloj controlado, ocultar o desmontar durante la lectura deja cero temporizadores. Volver inicia una sola lectura
- [ ] #3 Crear o borrar mantiene la actualización inmediata. Si coincide con un refresco en vuelo se conserva la última invalidación sin consultas simultáneas
<!-- AC:END -->
