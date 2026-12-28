---
id: TASK-666
title: Asignar las pruebas R24 a los niveles de coste actuales
status: To Do
assignee: []
created_date: '2026-12-28T09:38:40Z'
labels:
  - ci
  - r24
  - r24-14
dependencies:
  - TASK-644
priority: medium
ordinal: 666000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-14 · El repositorio ya mide quick y distingue frío y caliente. Cinco presupuestos adicionales podrían contradecir los vigentes.
Mapear L0 a L4 a cohortes y etapas existentes. Registrar duración fría e incremental, comandos y cobertura en el inventario actual. Conservar el umbral quick vigente y la validación completa de release. La referencia quick en caliente es 30 s. Verificar el valor vigente en la configuración antes de medir.
Antecedentes TASK-642
Base 1245cc5 · tools/pipeline-inventory/budget.mjs:14
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Comparar tres ejecuciones calientes y una fría por cohorte afectada y mostrar cada prueba con una etapa responsable.
- [ ] #2 Una prueba huérfana falla el inventario y los recorridos con GPU quedan fuera de quick.
<!-- AC:END -->
