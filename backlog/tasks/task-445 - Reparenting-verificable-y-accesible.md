---
id: TASK-445
title: Reparenting verificable y accesible
status: In Progress
assignee: []
created_date: '2026-12-25T22:02:43Z'
updated_date: '2026-12-25T22:27:15Z'
labels:
  - deuda-tecnica
  - consolidacion-r7
  - area:hierarchy
  - clase:task
  - oleada:consolidacion-r7
dependencies: []
priority: medium
type: task
ordinal: 445000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
E-013: tres intentos fallidos no prueban defecto del producto; caracterizar gesto real y reutilizar SceneApi.
Reserva: hierarchy
Referencias: Hierarchy, scene-api.ts, grab handle (localizar)
Antecedentes: TASK-16, TASK-30, ADR-0025
Origen: feedback del curso (R7 ampliado, evidencia E-*/L9 del paquete); sin milestone nuevo.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Sonda sin vídeo verifica gesto soportado y resultado semántico padre/hijo.
- [ ] #2 Ruta accesible por teclado o menú existente permite reparent sin arrastre; errores visibles y ciclos rechazados.
- [ ] #3 Prueba focal de reparent y Undo; documentar gesto real sin inventar HTML5 DnD.
<!-- AC:END -->
