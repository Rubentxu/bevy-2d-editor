---
id: TASK-575
title: Jugar una escena cualquiera en una ventana nativa de Bevy desde el proyecto
status: Done
assignee: []
created_date: '2026-12-27T14:54:08Z'
updated_date: '2026-12-27T21:07:31Z'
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
- [x] #1 Abrir con una orden el nivel 1 histórico y una escena ajena a LUMI, sin incrustar nombres del juego ni compilar por escena. Identificar proyecto, escena y perfil legacy.
- [ ] #2 Teclado real, cambio de foco sin teclas atascadas, pausa, reinicio, victoria, derrota, cierre sin procesos vivos. Ventana de Bevy sin servidor, editor ni npm.
- [x] #3 Separar entrada y presentación de simulación. Comparar resultado del script histórico con play-scene, conservar códigos de salida y documentar controles.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:31Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2 sin marcar: teclado real/foco en ventana Wayland NOT_RUN en el cierre. Seguimiento: partida humana (TASK-590 AC2).

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (gráfica NOT_RUN parcial). play-window (editor-bevy bin, autobins): una orden abre cualquier escena sin compilar por escena ni nombres incrustados (LUMI nivel-1 win 3/3 ticks=35 y Forest ajena verificadas); ventana Bevy real creada en sesión Wayland (log Vulkan, título con proyecto/escena/perfil), sin servidor/editor/npm. Lógica de teclado/foco/pausa/reinicio/win-lose/cierre limpio verificada headless (11 tests bin + 3 headless, rerun supervisorio verde); equivalencia byte a byte con play-scene y códigos 0/1/2/3 intactos. NOT_RUN declarado: inyección de teclas reales dentro de la ventana Wayland (invisible para xdotool; sin evdev en sesión del usuario) — cobertura humana pendiente vía TASK-590 (persona juega sin scripts) y TASK-582 (consumidor). Commit 660c991.
<!-- SECTION:FINAL_SUMMARY:END -->
