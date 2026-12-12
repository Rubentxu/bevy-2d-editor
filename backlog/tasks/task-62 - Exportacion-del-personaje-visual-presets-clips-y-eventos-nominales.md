---
id: TASK-62
title: 'Exportacion del personaje visual: presets, clips y eventos nominales'
status: To Do
assignee: []
created_date: '2026-12-12T23:26:07Z'
labels: []
dependencies:
  - TASK-58
  - TASK-60
  - TASK-61
ordinal: 62000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el mismo consumidor Bevy de B20-06 admite ademas los presets de material, los clips y la emision de eventos con nombre del personaje visual compartido entre preview y exportacion. Alcance explicito: garantizar el personaje visual y sus eventos nominales; ejecutar cualquier LogicGraph o script arbitrario es un alcance diferente y no se afirma. Depende de B20-03, B20-05 y B20-06. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-07.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Los presets de material del personaje se conservan en el consumidor Bevy exportado y se aplican igual que en preview.
- [ ] #2 Los clips exportados reproducen fotogramas, duraciones y bucle en el consumidor.
- [ ] #3 La emision de eventos con nombre (marcadores) se conserva y es observable en el consumidor.
- [ ] #4 Las construcciones no soportadas (p. ej. gameplay arbitrario) se declaran en avisos visibles; la exportacion parcial no aparenta compatibilidad total.
<!-- AC:END -->
