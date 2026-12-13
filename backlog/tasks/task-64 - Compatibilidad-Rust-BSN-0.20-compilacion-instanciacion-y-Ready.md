---
id: TASK-64
title: 'Compatibilidad Rust BSN 0.20: compilacion, instanciacion y Ready'
status: In Progress
assignee: []
created_date: '2026-12-12T23:26:12Z'
updated_date: '2026-12-13T02:08:08Z'
labels: []
dependencies:
  - TASK-56
ordinal: 64000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el emisor Rust BSN del editor compila e instancia su subconjunto soportado sobre la API de escenas de Bevy 0.20, comprobando Ready en esa ruta (senyal vinculada a la instanciacion y sus descendientes; con assets asincronos, spawn encolado y comprobacion de disponibilidad). Ready no certifica cargas ajenas a esa ruta ni sustituye el ciclo del preview, que crea entidades directamente. El dialecto BSN de archivo propio se mantiene separado. Depende de B20-01. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-09.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El Rust BSN generado compila contra Bevy 0.20 y el harness instancia el subconjunto soportado.
- [ ] #2 Ready se comprueba dentro de esa ruta de instanciacion; si el caso incluye assets asincronos se usa spawn encolado y se verifica su disponibilidad.
- [ ] #3 Las construcciones BSN no soportadas producen diagnostico explicito sin obligar a migrar todo el dominio.
- [ ] #4 El codec BSN de archivo propio y su corpus permanecen intactos y verdes; no se adopta el loader oficial no publicado.
<!-- AC:END -->
