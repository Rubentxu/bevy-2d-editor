---
id: TASK-535
title: Resolver publicación crates.io solo si hay consumidores Rust
status: In Progress
assignee: []
created_date: '2026-12-26T20:37:18Z'
updated_date: '2026-12-27T08:26:45Z'
labels:
  - r14
  - distribucion
  - draft
dependencies: []
priority: low
ordinal: 535000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-16] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-16). **Acción:** draft · **Prioridad:** low · **Oleada:** 4 TASK-315 Done con AC dry-run pendiente; TASK-348 definió decisión de nombres. No bloquear el binario ni web por publicación de librerías. Refinar/reabrir tarea original si aparece demanda y cuenta autorizada.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 [ ] Conservar AC original, resolver nombres, grafo y cargo publish --dry-run; publicación real solo autorizada.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Encaje estudiado (supervision): draft no comprometido. No hay demanda acreditada en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/nightly); se conserva como evaluacion condicionada a demanda real. No ejecutar sin esa demanda.
<!-- SECTION:NOTES:END -->
