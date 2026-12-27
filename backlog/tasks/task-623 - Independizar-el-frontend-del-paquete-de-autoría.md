---
id: TASK-623
title: Independizar el frontend del paquete de autoría
status: To Do
assignee: []
created_date: '2026-12-27T20:17:16Z'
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
