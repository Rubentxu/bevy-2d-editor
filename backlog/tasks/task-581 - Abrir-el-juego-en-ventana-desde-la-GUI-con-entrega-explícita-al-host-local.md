---
id: TASK-581
title: Abrir el juego en ventana desde la GUI con entrega explícita al host local
status: To Do
assignee: []
created_date: '2026-12-27T14:55:09Z'
labels: []
dependencies:
  - TASK-575
  - TASK-577
priority: high
ordinal: 581000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-08 · El proyecto OPFS del navegador no es el directorio nativo. Transferir una revisión precisa.
GUI de Play y adaptador del Studio instalado.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-41, TASK-523, TASK-526, TASK-537, TASK-553
Test GUI con teclado, cancelación, sesión caducada y confirmación de revisión en ventana real.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-08), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mantener Play integrado y añadir escena actual, proyecto desde inicio y ventana nativa. Permitir guardar, usar instantánea temporal o cancelar sin mutar el borrador ni el historial.
- [ ] #2 Studio vincula una sesión consentida a un proyecto y Player permitido. Verificar hash de transferencia, foco, detener y limpiar solo el proceso propio. Sin capacidad mostrar alternativa de paquete de entrada y CLI.
- [ ] #3 Prueba desde origen nuevo y dos proyectos abiertos. Sin ruta implícita, conexión silenciosa al host ni ejecución arbitraria. Cambiar puerto no finge conservar OPFS.
<!-- AC:END -->
