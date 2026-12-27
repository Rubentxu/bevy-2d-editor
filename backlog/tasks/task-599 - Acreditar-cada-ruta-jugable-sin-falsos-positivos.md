---
id: TASK-599
title: Acreditar cada ruta jugable sin falsos positivos
status: Done
assignee: []
created_date: '2026-12-27T20:13:45Z'
updated_date: '2026-12-27T21:04:28Z'
labels: []
dependencies: []
priority: high
ordinal: 599000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
L17-02 · Separar proceso vivo, reproducción de entradas, ventana controlada, Play de editor y API Rust. Conservar el histórico.
scripts/validar-campana-590.mjs e inventario de evidencias
Una persona implementa en copia aislada. Otra reproduce el caso de aceptación. Conservar evidencia antes y después.
Antecedentes TASK-590, TASK-578, TASK-581
R17 · logs/cotejo.py, window-test.patch y lumi_preview.rs. El indicador agregado debe ser parcial cuando falte una superficie obligatoria.
Fuente: Bevy-2D-R22-Rust.zip (L17-02), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Publicar estado por nivel, ruta, SHA del Player y fuente. Un timeout y un adaptador simulado nunca acreditan interacción.
- [ ] #2 Comparar trazas no vacías, puntuación, salto, contacto y primer paso divergente. El reinicio valida posición y marcador. Probar los otros siete controles o limitar el mensaje al control observado.
- [ ] #3 Comparar el paquete intacto con entradas externas. Registrar aparte la copia con scripts y la partida humana solicitada en AC2.
- [ ] #4 Registrar los datos de carga por identificador estable antes del primer tick. Una diferencia deliberada de collider debe señalar la entidad correcta.
- [ ] #5 Distinguir resultado declarado de validación y victoria observada. Un recibo passed a cero pasos jamás certifica nivel superado.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Acreditación endurecida en el harness (sin tocar el juego): cada celda nivel×ruta publica status, SHA-256 y fuente; el timeout de ventana ya no acredita (NOT_RUN alive_only); paquete intacto y copia con scripts van separados (intacto: cadena sin scripts NOT_RUN results=0, no disfrazado); trazas comparadas por sha, contactos por incrementos, salto por apex, reinicio con tick post-restart; declarado≠observado en cada ruta. Verificado supervisor: test-validar-campana-590 PASS (baseline PARTIAL honesto; mutación pickup_1 → FAIL nivel-3, nivel-1 sigue PASS). Commit c2dcec8. Condición: que el export embarque los scripts de campaña haría el paquete intacto acreditable (sucesora si se desea).
<!-- SECTION:FINAL_SUMMARY:END -->
