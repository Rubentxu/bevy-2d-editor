---
id: TASK-638
title: Jugar la campaña de LUMI a mano sin scripts y registrar el resultado
status: To Do
assignee: []
created_date: '2026-12-27T21:07:55Z'
labels: []
dependencies: []
priority: high
ordinal: 638000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de la cláusula humana de TASK-590 AC2 y TASK-575 AC2 (reconciliación TASK-608). Una persona juega el paquete distribuido: salto con teclado real, fallo, reinicio y transición entre niveles sin scripts, en ventana real. Registrar resultado observado por nivel, no inferido.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Partida humana nivel a nivel (8 niveles) con salto/fallo/reinicio/transición observados en ventana real; resultado registrado con revisión exacta del paquete.
- [ ] #2 El foco de ventana y las teclas reales (Space/ArrowUp/A/D) quedan acreditados o su fallo queda descrito con causa.
- [ ] #3 Ningún veredicto automatizado se presenta como partida humana: lo no jugado se marca NOT_RUN.
<!-- AC:END -->
