---
id: TASK-584
title: Ver y oír el mismo juego al exportar animaciones y efectos
status: Done
assignee: []
created_date: '2026-12-27T14:55:35Z'
updated_date: '2026-12-27T21:07:38Z'
labels: []
dependencies:
  - TASK-577
  - TASK-580
priority: medium
ordinal: 584000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-14 · Evitar exportaciones con dibujos sustituidos, animaciones estáticas o archivos de sonido sin consumidor.
Presentación del Player y resolución de recursos.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-62, TASK-198, TASK-219, TASK-226, TASK-567, TASK-569
Capturas por estado y comparación con tolerancia visual, evento de audio y prueba en equipo con salida.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-14), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Probar recortes del atlas, transparencia, fuente, dos instantes de clip y efecto de recogida. Rig, shader o plugin sin soporte explícito genera diagnóstico accionable.
- [ ] #2 Salto, recogida y victoria disparan una vez su WAV. El modo sin dispositivo de audio sigue siendo jugable con aviso. Confirmar escucha real o declarar pendiente.
- [x] #3 Comprobar referencias y licencias dentro del paquete trasladado. Presentación no cambia la trayectoria ni el score.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:38Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2 sin marcar: escucha real NOT_RUN audible. Seguimiento de audio creado en esta reconciliación.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (cableado en play-window delegado a TASK-583). player_presentation.rs: resolve_sprite (atlas/UV/alfa probados, spawn Sprite real rect (64,0)), clip_sample_instants dos instantes + wrap, capa raster offscreen verde (test #[ignore] del harness), resolve_font probado sintéticamente (ninguna escena declara fuente hoy, declarado), pickup_effect_for con constantes gameplay-runtime. Diagnósticos PlanDiagnostic bloqueantes unsupported_graphic/plugin con hint. AudioCueBus: un WAV por evento (dedupe), banco regenera byte a byte salto/recogida/victoria (seeds 5691-93), consumidor Bevy real probado; sin dispositivo jugable con aviso NOT_RUN audible declarado. verify_package sobre fixture TASK-580 (missing_file y licencia sin cubrir nombrados). Invariancia trayectoria/score probada con/sin presentación. Verificado supervisor: player_presentation 15/15 (+1 ignored). Commit 8cf719c. Pendiente: cableado fino en play-window (asignado a TASK-583 vía followup).
<!-- SECTION:FINAL_SUMMARY:END -->
