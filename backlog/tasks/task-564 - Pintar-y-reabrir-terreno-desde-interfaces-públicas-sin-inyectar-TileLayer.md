---
id: TASK-564
title: Pintar y reabrir terreno desde interfaces públicas sin inyectar TileLayer
status: Done
assignee: []
created_date: '2026-12-27T08:58:36Z'
updated_date: '2026-12-27T11:31:16Z'
labels:
  - r15
  - lumi
dependencies: []
priority: medium
ordinal: 564000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[LUMI-10|] Propuesta R15 LUMI (paquete Bevy-2D-R15-LUMI-backlog.zip, /tmp/r15/tarjetas.md#LUMI-10; objetivo en /tmp/r15/objetivo.md, encaje en /tmp/r15/encaje.md). Antecedentes TASK-96, TASK-140, TASK-201, TASK-215 · GAME-05, GAME-06, GAME-18 Forest Adventure introduce tres capas escribiendo JSON. Confirmar primero si la operación pública actual lo resuelve. Ruta de autoría de capas, test de contrato y ejemplo mínimo. - [ ] En proyecto vacío localizar o crear capa por GUI y por interfaz nativa declarada. Pintar, borrar y recargar conservando celdas vecinas. - [ ] Si falta operación, identificar seam de autoría existente y proponer la ampliación mínima, con decisión de exposición. Si ya existe, actualizar ejemplo sin nueva API. - [ ] El ejemplo demuestra la vía pública o declara explícitamente la preparación adicional. Una escritura privada no acredita paridad. Diferencial de capa y celda tras reabrir. Documentar soporte parcial y enlazar corrección real.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 En proyecto vacío localizar o crear capa por GUI y por interfaz nativa declarada. Pintar, borrar y recargar conservando celdas vecinas.
- [x] #2 Si falta operación, identificar seam de autoría existente y proponer la ampliación mínima, con decisión de exposición. Si ya existe, actualizar ejemplo sin nueva API.
- [x] #3 El ejemplo demuestra la vía pública o declara explícitamente la preparación adicional. Una escritura privada no acredita paridad.
<!-- AC:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
Iteracion LUMI-1 (TASK-558 H6): tampoco existe op publica de crear capa de tiles (paintTile devuelve 'scene not found: ground'); este alcance debe cerrar la creacion de capa por superficie publica, no solo pintar sobre una existente.
<!-- SECTION:NOTES:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: tsc 0 sobre 23138b7. Antes pintar exigia que la capa existiera (crearla solo era GUI; por SDK/CLI habia que inyectar TileLayer en JSON, hueco H6 de TASK-558). Ahora hay op publica de creacion de capa de tiles en CLI/SDK/MCP: crear+ pintar+guardar+reabrir por superficie publica con identidad estable, sin inyeccion. Evidencia por superficie segun worker.
<!-- SECTION:FINAL_SUMMARY:END -->
