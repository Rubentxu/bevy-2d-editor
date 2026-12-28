---
id: TASK-629
title: Retirar el SDK TypeScript del producto y de la release
status: Done
assignee: []
created_date: '2026-12-27T20:18:25Z'
updated_date: '2026-12-28T00:49:54Z'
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

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
SDK TypeScript retirado del producto y de la release: frontend/src/sdk eliminado tras grep exhaustivo (0 imports de producción, verificado supervisor), kits y productores TS sustituidos por CLI/generator Rust y verify-cli puro, manifiesto nuevo sin versions_checked.sdk (typescript_sdk.status=retired; los lectores aceptan la histórica si concuerda), sin release npm ni alias de compatibilidad y sin borrar versiones históricas (fixtures y manifiestos viejos conservados). Ensayo real verify→promote→revertir sobre candidata nueva (sdk=<absent: new-shape>) y sobre copia histórica (sdk=0.110.13 verifica; sdk=0.0.0 rechazada), con la candidata intacta tras revertir (sha256 OK); identidad 49/49 y promoción 47/47 reparadas (fixture con los bins nuevos de TASK-604). Servidor Rust conservado como protocolo NDJSON propio (session.close/EOF exit 0) y evidencias etiquetadas por superficie sin cruzar CLI con API Rust. Instalación desde cero: clean-install 50/50, agent-installed 33 pass, rust-consumer-installed 11/11, tsc+vite build sin el paquete. Commit c821386 (63 ficheros, +748/−10424). NOT_RUN: publicación npm/tag/release real (exige autorización del operador; no ejecutada), editor-code-mode funcional sin proveedor OpenSandbox, pasos de journey con conteos desfasados previos (discover-mcp/diagnose, no tocados), test-validar-campana nivel-3 rojo por WIP ajeno de TASK-636 en curso al verificar, lumi_rs03 6/7 por deriva previa de fixture 633.
<!-- SECTION:FINAL_SUMMARY:END -->
