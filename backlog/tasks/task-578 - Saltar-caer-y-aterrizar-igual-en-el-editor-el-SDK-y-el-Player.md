---
id: TASK-578
title: Saltar, caer y aterrizar igual en el editor, el SDK y el Player
status: To Do
assignee: []
created_date: '2026-12-27T14:54:43Z'
labels: []
dependencies:
  - TASK-575
  - TASK-576
priority: high
ordinal: 578000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-03 · Un perfil de plataformas compartido debe permitir predecir la partida desde el editor.
Simulación de plataformas, esquema y migración optativa de escena.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-147, TASK-175, TASK-203, TASK-452, TASK-555
Fixture de salto con ascenso, ápice, aterrizaje y segundo salto. Medir tres tasas de render y headless.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-03), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Colisionadores con unidades y anclaje explícitos, gravedad, velocidad límite, contacto de suelo, caída desde borde, plataformas atravesables según regla y segundo salto solo tras aterrizar. No depender de textura cargada.
- [ ] #2 Fijar paso, subpasos y orden de recolección, impacto y meta. Verificar suelo fino, pausa larga, input mantenido, reinicio, dos actores y pérdida de foco.
- [ ] #3 Reproducir la misma escena y entradas en Play WASM, SDK, play-scene y ventana. Coinciden eventos y resultado. Explicar primera diferencia cuantitativa con tolerancia acordada. El proyecto antiguo conserva su perfil.
<!-- AC:END -->
