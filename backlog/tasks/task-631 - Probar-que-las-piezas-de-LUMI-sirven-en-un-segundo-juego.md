---
id: TASK-631
title: Probar que las piezas de LUMI sirven en un segundo juego
status: Done
assignee: []
created_date: '2026-12-27T20:18:45Z'
updated_date: '2026-12-28T00:04:51Z'
labels: []
dependencies:
  - TASK-622
  - TASK-630
  - TASK-597
priority: medium
ordinal: 631000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
KIT-04 · Crear un entrenamiento con cronómetro, checkpoint y retorno al menú sin campaña. Migrar LUMI sobre una copia cotejando escena a escena.
ejemplo de entrenamiento y proyecto LUMI derivado
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-555, TASK-569, TASK-574
Matrices de dependencias y trazas de los dos proyectos.
Fuente: Bevy-2D-R22-Rust.zip (KIT-04), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Ambos proyectos usan el mismo kit de movimiento, lógica y pantalla de pausa. Sin copiar sistemas ni depender del nombre LUMI.
- [ ] #2 Cada uno abre desde una instalación limpia, con proyecto y artefactos independientes. El proyecto original conserva edición y arranque.
- [ ] #3 Registrar tiempos, pasos manuales y primer error de autoría con GUI y API Rust.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
El kit de LUMI sirve en un segundo juego sin copiar sistemas ni depender del nombre: entrenamiento con cronómetro 60Hz, checkpoint (snapshot del gate) y retorno a menú sin CampaignRunner, más copia derivada de LUMI (examples/lumi-derivado, de escenas pre-TASK-633) cotejada escena a escena (8/8 hashes canónicos; solo perfil 650/1400/900 + colliders + origen al centro del kit). Comparten rust_consumer::kit (movimiento), GateSemillas (lógica) y ScreenStack de TASK-630 tras feature opt-in pantalla-bevy. RED previo: ScreenStack inalcanzable desde el consumidor (E0433) y escenas originales sin kit (héroe legado, cero colliders). Verde: ambos acreditan por el mismo gate y recorren idéntica traza de pausa con el cronómetro congelado; instalaciones limpias independientes con el original intacto hash a hash; 4 pasos manuales registrados con primer error invalid_input sin escribir y lecturas 00:10.00/00:15.00 por API Rust. Verificado supervisor: segundo_juego631 6/6 con feature. Commit 6a57f9d. NOT_RUN: ventana/navegador (la pila aún no la consume el Player, condición TASK-630); scripts legados sobre la copia no reproducen la escalera original (ruta ganadora re-autorada, pendiente); entrada de galería sin crear para no tocar el pin ajeno.
<!-- SECTION:FINAL_SUMMARY:END -->
