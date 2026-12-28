---
id: TASK-667
title: Comparar el nivel 3 entre Play, Player y el ejecutor Rust
status: To Do
assignee: []
created_date: '2026-12-28T09:38:49Z'
labels:
  - paridad
  - r24
  - r24-15a
dependencies:
  - TASK-659
priority: medium
ordinal: 667000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
R24-15a · El paquete ya acredita ocho niveles y los lotes agénticos se prueban aparte. Falta comparar la misma intención entre rutas.
Usar el guion de TASK-643 desde Play y Player, y la ruta Rust de CLI. Definir una traza común por revisión, reglas, entrada, tick y progreso. Distinguir los tokens de los pasos físicos. Mantener los ocho niveles y la partida humana independientes.
Antecedentes TASK-637
Base 1245cc5 · scripts/validar-qa01-637.mjs:13
Entregar con revisión, prueba ejecutada y resultado por criterio. Indicar NOT_RUN si falta evidencia.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se contrasta victoria con 4 de 4 en el nivel 3 de la base. El mismo comparador admite los otros siete guiones sin copiarlos.
- [ ] #2 Una divergencia identifica la primera diferencia y una ruta no ejecutada queda NOT_RUN, sin heredar el resultado de otra.
<!-- AC:END -->
