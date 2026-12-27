---
id: TASK-629
title: Retirar el SDK TypeScript del producto y de la release
status: To Do
assignee: []
created_date: '2026-12-27T20:18:25Z'
labels: []
dependencies:
  - TASK-623
  - TASK-624
  - TASK-625
  - TASK-602
  - TASK-627
priority: high
ordinal: 629000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
RS-05 · Versionar el manifiesto sin versions_checked.sdk de npm para nuevas entregas. Comunicar el corte. No borrar versiones históricas.
package-release, verify, promote, pruebas instaladas e inventario
Una entrega aislada y verificación independiente antes de retirar el consumidor anterior.
Antecedentes TASK-334, TASK-587, TASK-588
R22 · consumidores.md y sustitucion.csv. Comparar resultados con la versión congelada.
Fuente: Bevy-2D-R22-Rust.zip (RS-05), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Cero consumidores de producción del paquete. Sin release de npm ni alias de compatibilidad. GUI, kits y operación CLI instalados desde cero.
- [ ] #2 Verificar, promover en ensayo y revertir una candidata sin TypeScript SDK. Leer una candidata histórica.
- [ ] #3 Conservar el servidor Rust y comprobar protocolo y cierre. Ninguna evidencia de CLI se etiqueta automáticamente como prueba de API Rust.
<!-- AC:END -->
