---
id: TASK-623
title: Independizar el frontend del paquete de autoría
status: Done
assignee: []
created_date: '2026-12-27T20:17:16Z'
updated_date: '2026-12-27T21:16:08Z'
labels: []
dependencies: []
priority: high
ordinal: 623000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-02 · Llevar códigos al contrato Rust y limitar el puente visual a la conversión de datos. Separar tipos de Node usados por pruebas.
EditorGateway, importers y pruebas de puente
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-336, TASK-421
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 El frontend pasa tsc sin src/sdk y sin duplicar la biblioteca.
- [ ] #2 Los errores conservan revisión, recursos divergentes y recuperación. Verificar E-014 y WebMCP con su adaptador.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El frontend ya no importa de src/sdk (0 imports fuera del propio paquete, que queda intacto hasta RS-05): nuevo typed-wasm-error.ts como única conversión del puente leyendo error_object() de los servicios Rust (código/mensaje, expected/actual_revision, cause/recovery/divergent_resources); el vocabulario de códigos sigue siendo el Rust ErrorCode::ALL del golden, sin duplicar la biblioteca ni inventar códigos. Tipos Node de pruebas separados en node-test-types.d.ts. Verificado supervisor: grep de imports vacío fuera de src/sdk y node-proofs quick exit 0 (WebMCP 366 aserciones, bridge-call 108; E-014 conserva revisión/recuperación/divergentes, única diferencia aditiva expected/actualRevision como el golden). Commit 80a12a3. Condición: revisión/recuperación aún no se pluman a DispatchResult/ReadResult del gateway (significado de revision congelado por TASK-428). NOT_RUN: specs Playwright E-014 en navegador, lane de navegador de importers, build Vite en navegador.
<!-- SECTION:FINAL_SUMMARY:END -->
