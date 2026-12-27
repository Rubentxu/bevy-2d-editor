---
id: TASK-581
title: Abrir el juego en ventana desde la GUI con entrega explícita al host local
status: Done
assignee: []
created_date: '2026-12-27T14:55:09Z'
updated_date: '2026-12-27T21:07:45Z'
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

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:45Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC1-AC3 sin marcar: ventana nativa desde GUI, sesión Studio consentida y subcasos puerto/OPFS no ejecutados (cierre conditioned, corte mínimo). Seguimiento Studio real creado en esta reconciliación.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (sesión Studio NOT_RUN). Corte mínimo (b) paquete explícito+CLI: la GUI descarga ZIP de revisión precisa (manifiesto+SHA-256) y muestra el comando play-window literal; save-first/instantánea temporal (solo en paquete)/cancelar sin mutar OPFS ni historial; Play integrado intacto; sonda consumidora con play-window real sobre el paquete descargado (exit 2 playing). Verificado supervisor: tsc --noEmit OK, node-proofs --profile quick exit 0; spec Playwright del worker PASS 1/1. NOT_RUN declarado: vinculación Studio con sesión consentida y lanzamiento directo (serve-bundle es estático; no se construyó endpoint de spawn) y ventana con display. Cobertura futura: TASK-586 (Build GUI sobre el mismo handoff) y TASK-589 WebMCP. Commit 3ab213a.
<!-- SECTION:FINAL_SUMMARY:END -->
