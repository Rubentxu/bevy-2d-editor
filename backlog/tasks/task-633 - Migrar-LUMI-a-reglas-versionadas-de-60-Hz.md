---
id: TASK-633
title: Migrar LUMI a reglas versionadas de 60 Hz
status: To Do
assignee: []
created_date: '2026-12-27T20:19:05Z'
labels: []
dependencies:
  - TASK-611
  - TASK-610
priority: high
ordinal: 633000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
SIM-06 · Conservar los perfiles históricos y declarar la versión efectiva en proyecto, replay y paquete.
ReplayHeader, Gameplay Lab, proyecto, plantilla y campaña
Una persona implementa en ámbito aislado. Otra contrasta el caso negativo y el resultado observable.
Antecedentes TASK-578, TASK-583, TASK-584
R19 y corpus antiguo Forest Adventure.
Fuente: Bevy-2D-R22-Rust.zip (SIM-06), integración 2026-12-27 sobre 1b8577e.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Un token de 100 ms equivale a seis pasos con un único flanco. Las rutas alternativas ganan y las originales 3 y 5 detectan impacto.
- [ ] #2 Un proyectil y temporizadores conservan duración física. Una versión desconocida detiene la carga con diagnóstico.
- [ ] #3 Comprobar el mismo resultado durante pausa, cambio de nivel y reinicio.
<!-- AC:END -->
