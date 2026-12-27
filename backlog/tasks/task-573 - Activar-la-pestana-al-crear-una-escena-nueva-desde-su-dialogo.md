---
id: TASK-573
title: Activar la pestana al crear una escena nueva desde su dialogo
status: Done
assignee: []
created_date: '2026-12-27T10:25:45Z'
updated_date: '2026-12-27T11:15:25Z'
labels:
  - r15
  - lumi
  - mejora
dependencies: []
priority: high
ordinal: 573000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Iteracion LUMI-1 (TASK-557 paso 2): crear escena con el dialogo la deja registrada pero NO activada; se sigue editando Default Scene y el nombre lo porta el dialogo de guardar. Friccion de orientacion al primer uso (TASK-537 hizo la multi-escena navegable; esto es el gesto de creacion).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Crear escena desde el dialogo la activa (o el dialogo ofrece activarla y lo nombra)
- [x] #2 Cancelacion posterior conserva la pestana activa previa
- [x] #3 Spec focal crear->editar en la nueva sin cambio manual de pestana
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre e77bcd3. handleNewScene solo registraba la escena sin cambiar a ella; se seguia editando la anterior. Ahora crear desde el dialogo activa la pestana nueva reutilizando la guardia de no-guardados (con dirty espera resolucion) y cancelar no toca la activa. Spec focal y regresion 537 segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
