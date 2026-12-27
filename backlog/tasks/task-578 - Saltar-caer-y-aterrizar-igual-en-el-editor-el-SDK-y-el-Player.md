---
id: TASK-578
title: Saltar, caer y aterrizar igual en el editor, el SDK y el Player
status: Done
assignee: []
created_date: '2026-12-27T14:54:43Z'
updated_date: '2026-12-27T21:07:33Z'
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
- [x] #2 Fijar paso, subpasos y orden de recolección, impacto y meta. Verificar suelo fino, pausa larga, input mantenido, reinicio, dos actores y pérdida de foco.
- [ ] #3 Reproducir la misma escena y entradas en Play WASM, SDK, play-scene y ventana. Coinciden eventos y resultado. Explicar primera diferencia cuantitativa con tolerancia acordada. El proyecto antiguo conserva su perfil.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:33Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC1 parcial y AC3 sin marcar: doble integración LogicBinding+PlatformProfile sin traza (NOT_RUN); Play WASM real NOT_RUN. Sucesora: TASK-612.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (límites declarados). game.PlatformProfile/PlatformCollider + platform_step (gravedad 1400/terminal 900/salto 650, barrido, one-way, segundo salto solo grounded, sin textura); legacy intacto sin perfil. Subpaso fijo 1/60 cap 600, orden edge→lanzamiento→subpasos→patrol→pickup→meta. Paridad medida: play-scene=ventana tick a tick (tol 1e-4), Play≈preview nativo (WASM real NOT_RUN declarado), tasas 30/60/144 ápice ≤2u. Cableado 579 en play-window por tick. Verificado supervisor: gameplay-runtime 68/68. Commit 4641f18. Límites: (a) LogicBinding+PlatformProfile integraría dos veces en Play (guarda spawner fuera de reserva); (b) ruta script de play-scene no evalúa LogicBinding (ausencia fijada en TASK-555, no física); (c) fallo --ignored TASK-555 40.000004 vs 40.0 intacto sin reescribir.
<!-- SECTION:FINAL_SUMMARY:END -->
