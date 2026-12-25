---
id: TASK-64
title: 'Compatibilidad Rust BSN 0.20: compilacion, instanciacion y Ready'
status: Done
assignee: []
created_date: '2026-12-12T23:26:12Z'
updated_date: '2026-12-25T09:19:02Z'
labels:
  - area:rust
  - clase:task
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-56
type: task
ordinal: 64000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: el emisor Rust BSN del editor compila e instancia su subconjunto soportado sobre la API de escenas de Bevy 0.20, comprobando Ready en esa ruta (senyal vinculada a la instanciacion y sus descendientes; con assets asincronos, spawn encolado y comprobacion de disponibilidad). Ready no certifica cargas ajenas a esa ruta ni sustituye el ciclo del preview, que crea entidades directamente. El dialecto BSN de archivo propio se mantiene separado. Depende de B20-01. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-09.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 El Rust BSN generado compila contra Bevy 0.20 y el harness instancia el subconjunto soportado. *(Verificado: subconjunto exacto documentado (raiz unica, cuerpos inline, Name/Transform/Sprite+Anchor, game.* escalares, Children); incompatibilidades 0.20 corregidas en el emisor; test de instanciacion de las 4 entidades platformer-minimal verde.)*
- [x] #2 Ready se comprueba dentro de esa ruta de instanciacion; si el caso incluye assets asincronos se usa spawn encolado y se verifica su disponibilidad. *(Verificado: bsn_ready 3/3 — inmediato (una vez por entidad, componentes), descendientes (hijo antes que raiz), encolado con imagen asincrona conduciendo hasta Assets<Image>.)*
- [x] #3 Las construcciones BSN no soportadas producen diagnostico explicito sin obligar a migrar todo el dominio. *(Verificado: ExportWarning con entidad para tipos/campos no soportados y nuevos para SceneComponent/extension_data/patches/relaciones no-Child/ids invalidos; el resto emite. SpawnReport.skipped_type_ids en JSON.)*
- [x] #4 El codec BSN de archivo propio y su corpus permanecen intactos y verdes; no se adopta el loader oficial no publicado. *(Verificado: bsn_export/bsn_import/bsn_ir sin tocar; bsn_roundtrip_corpus 12/12; assets anidados :x.bsn no usados.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-64)**: el emisor Rust BSN se corrige a la API 0.20 y se demuestra con instancias reales en el harness; el dialecto de archivo propio permanece separado e intacto.
- **Evidencia**: bsn_codegen 10/10, canonical 4/4, corpus 12/12, harness unit 3/3, bsn_ready 3/3, load_sample 1/1; CI 13/13 en PR #254.
- **Residuales**: campos game.* enteros JSON para f32 pueden no coercer (emision sin esquema); SceneComponent/patches/extension_data diagnosticados pero no emitidos (usar dialecto de archivo para fidelidad).
- **Merge**: PR #254 squash `252eb51` en `origin/main`; CI 13/13 pass.
