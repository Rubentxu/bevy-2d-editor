---
id: TASK-631
title: Probar que las piezas de LUMI sirven en un segundo juego
status: To Do
assignee: []
created_date: '2026-12-27T20:18:45Z'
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
