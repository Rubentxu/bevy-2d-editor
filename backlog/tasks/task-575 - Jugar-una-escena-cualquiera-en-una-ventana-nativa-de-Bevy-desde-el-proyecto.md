---
id: TASK-575
title: Jugar una escena cualquiera en una ventana nativa de Bevy desde el proyecto
status: To Do
assignee: []
created_date: '2026-12-27T14:54:08Z'
labels: []
dependencies: []
priority: high
ordinal: 575000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-01 · Primer resultado visible con bevy2d play. Preservar play-scene para entradas guionizadas.
Player nativo y adaptador CLI. Reutilizar loader del harness y gameplay-runtime.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-172, TASK-190, TASK-203, TASK-342, TASK-555, TASK-571
Captura de ventana con acción y cambio de posición, más resultado de replay. Si no hay display, prueba gráfica NOT_RUN.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-01), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Abrir con una orden el nivel 1 histórico y una escena ajena a LUMI, sin incrustar nombres del juego ni compilar por escena. Identificar proyecto, escena y perfil legacy.
- [ ] #2 Teclado real, cambio de foco sin teclas atascadas, pausa, reinicio, victoria, derrota, cierre sin procesos vivos. Ventana de Bevy sin servidor, editor ni npm.
- [ ] #3 Separar entrada y presentación de simulación. Comparar resultado del script histórico con play-scene, conservar códigos de salida y documentar controles.
<!-- AC:END -->
