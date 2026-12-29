---
id: DRAFT-6
title: Decidir si conviene un editor general de partículas
status: Draft
assignee: []
created_date: '2026-12-29T10:46:10Z'
labels:
  - estudios-2d
  - investigación
  - agent-first
dependencies: []
references:
  - crates/gameplay-runtime/src/collision.rs
priority: low
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Contrastar Effekseer, hojas precalculadas y efectos Bevy a partir de dos casos distintos.

Reutilizar TASK-655, TASK-569. Punto de entrada en crates/gameplay-runtime/src/collision.rs.

Hipótesis pendiente de contraste. Resolver antes de comprometer una interfaz o un formato.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Medir memoria, tiempo, tamaño y reutilización de una recogida y una estela.
- [ ] #2 Identificar qué contrato de emisor, persistencia, semilla y consumo falta en Rust.
- [ ] #3 Elegir integración externa, recurso horneado o editor nativo con coste reproducible. No publicar un botón vacío.
<!-- AC:END -->
