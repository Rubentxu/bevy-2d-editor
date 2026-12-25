---
id: TASK-62
title: 'Exportacion del personaje visual: presets, clips y eventos nominales'
status: Done
assignee: []
created_date: '2026-12-12T23:26:07Z'
updated_date: '2026-12-25T09:19:01Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-58
  - TASK-60
  - TASK-61
type: task
ordinal: 62000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el mismo consumidor Bevy de B20-06 admite ademas los presets de material, los clips y la emision de eventos con nombre del personaje visual compartido entre preview y exportacion. Alcance explicito: garantizar el personaje visual y sus eventos nominales; ejecutar cualquier LogicGraph o script arbitrario es un alcance diferente y no se afirma. Depende de B20-03, B20-05 y B20-06. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-07.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Los presets de material del personaje se conservan en el consumidor Bevy exportado y se aplican igual que en preview.
- [x] #2 Los clips exportados reproducen fotogramas, duraciones y bucle en el consumidor.
- [ ] #3 La emision de eventos con nombre (marcadores) se conserva y es observable en el consumidor.
- [x] #4 Las construcciones no soportadas (p. ej. gameplay arbitrario) se declaran en avisos visibles; la exportacion parcial no aparenta compatibilidad total.
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-13, TASK-62)**: el exportador emite el personaje visual completo de forma condicional (la escena minima de TASK-61 queda byte-identica): presets como materiales reales con los mismos shaders y parametros que preview; clips como datos con sistema de avance en el consumidor; marcadores como mensajes con nombre. Ningun LogicGraph se ejecuta en el consumidor.
- **Evidencia**: harness compila y ejecuta el modulo generado del personaje (efecto de preset sobre pixeles via espejo CPU y registro de shader, avance de fotogramas con bucle y sujecion sin bucle, eventos walk:beat/walk:step/idle:done observados); regresion TASK-61 en verde; editor-bevy en verde; CI 13/13 en PR #262 con paso nuevo que ejecuta los tests del harness.
- **Residual honesto**: el harness no tiene renderer; la ejecucion GPU del shader no se ejerce (se verifican registro del shader, assets de material con parametros y matematica exacta via espejo CPU). Equivalencia de pixeles renderizados inferida de fuente identica + espejo, no observada en pantalla.
- **Merge**: PR #262 squash `ee2ccd8` en `origin/main`.
