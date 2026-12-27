---
id: TASK-536
title: Evaluar canal nightly solo si existe cohort de validadores
status: In Progress
assignee: []
created_date: '2026-12-26T20:37:27Z'
updated_date: '2026-12-27T08:26:46Z'
labels:
  - r14
  - distribucion
  - draft
dependencies: []
priority: low
ordinal: 536000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-17] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-17). **Acción:** draft · **Prioridad:** low · **Oleada:** 4 No multiplicar ramas, builds o soporte por defecto. Stable y beta/RC cubren primera entrega; nightly solo si hay usuarios que necesitan commits frecuentes y evidencias automáticas identificadas.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Decisión con coste medido y política de retención/compatibilidad; sin mezclar nightlies con el canal estable ni OPFS incompatible.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Encaje estudiado (supervision): draft no comprometido. No hay demanda acreditada en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/nightly); se conserva como evaluacion condicionada a demanda real. No ejecutar sin esa demanda.
<!-- SECTION:NOTES:END -->
