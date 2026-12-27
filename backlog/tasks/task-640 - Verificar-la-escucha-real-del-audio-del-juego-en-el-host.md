---
id: TASK-640
title: Verificar la escucha real del audio del juego en el host
status: Done
assignee: []
created_date: '2026-12-27T21:09:26Z'
updated_date: '2026-12-27T21:57:39Z'
labels: []
dependencies: []
priority: medium
ordinal: 640000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-584 AC2 (reconciliación TASK-608): la escucha real quedó NOT_RUN audible en el cierre. Verificar que el audio del paquete suena en el host del usuario (o falla con causa visible), sin confundir síntesis headless con escucha.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Escucha real ejecutada en host con salida de audio y resultado registrado, o fallo descrito con causa y recuperación.
- [ ] #2 La síntesis sin dispositivo se reporta como tal y nunca como escucha verificada.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Escucha real acreditada en este host: los tres cues del paquete (salto/recogida/victoria) llegaron al sink por defecto real (HDMI BenQ vía PipeWire) tanto por ALSA directo (aplay, streams vistos en vivo 0.46/0.45/0.71s) como por la pila Bevy de play-window (rodio/cpal: sink insertado a 1-7ms y vaciado con consumo real 246/302/636ms, repetido 240/295/642ms). Verificado supervisor re-ejecutando scripts/task640-listen-check.sh: TASK640-RESULT PASS. La sonda task640_real_listening está #[ignore] (suite por defecto sin sonido) y sin dispositivo cae como NOT_RUN explícito, nunca como escucha verificada; la síntesis headless de TASK-584 queda descrita como tal. Commit e0db4c9. Condición: defecto latente en el proxy de dispositivo de play-window (Assets<AudioSource>.is_some() es true aunque no haya dispositivo; Bevy silencia) — corrección futura sondeando el sink rodio/cpal, fuera de esta reserva. HALLAZGO: preview web/WASM no consume audio en absoluto (sin AudioPlayer ni AudioContext) — queda como condición para la lane de preview. NOT_RUN: oído humano (territorio TASK-638) y ventana con teclado físico.
<!-- SECTION:FINAL_SUMMARY:END -->
