# Composable Demo — defectos y límites registrados (TASK-205)

Hallados construyendo y jugando esta demo. Los sistémicos ya
registrados en `examples/forest-adventure/DEFECTS.md` (D1–D10) se
referencian; aquí solo se anota cómo muerden en estas escenas.
Ningún crate del core se editó para hacer funcionar la demo.

## CD1 — Sin gravedad: el «salto» es un carril aéreo permanente

- Hereda forest D1 (`gameplay-runtime/src/jump.rs`: impulso
  `jump_force * 0.1` en flanco de subida, sin gravedad ni suelo).
  Tras saltar, el jugador **nunca baja**: pickups, hazard y meta
  van a dos alturas (y=0 suelo / y=40 aéreo) y el orden importa —
  en `score-gate` la meta va a y=0 porque el camino ganador no
  salta; en `hop-pickups`/`patrol-dodge` meta y último pickup van
  a y=40 porque el ganador salta una vez.
- Severidad: ALTA (de producto; ya registrada como D1).

## CD2 — Plataformas decorativas (sin cuerpo sólido)

- Hereda el residuo de forest D3: `Ground`/`Platform*` son sprites
  sin AABB; no hay apoyo, bloqueo ni empuje. En esta demo las
  plataformas existen solo como composición visual/arquitectónica.
- Severidad: MEDIA (residuo ya registrado).

## CD3 — Sin capa de tiles en esta demo (fuera de alcance, a propósito)

- Forest D4: `runtime.launch` construye el documento con
  `layers: Vec::new()` y no hay op pública de crear capas. Esta
  demo **no** siembra capas tile: el terreno jugable son entidades
  y la representación editorial por tiles queda fuera. Diferencia
  deliberada de alcance frente a TASK-201 (allí sí se pinta vía
  `asset-paint-tile` con siembra documentada).
- Severidad: MEDIA-ALTA (ya registrada como D4).

## CD4 — Export BSN por entidad (una raíz, silencio en multi-raíz)

- Hereda forest D8 (`bsn_ir_from_scene_asset` toma la primera
  entidad): cada escenario exporta un `spawn_*` por entidad en
  `export/*.bsn` y el test los compone en orden. Un export directo
  de la escena completa emitiría solo la primera entidad.
- Severidad: MEDIA (ya registrada como D8).

## CD5 — GUI de navegador NOT_RUN; sesión nativa probada

- Evidencia de entorno: en este worktree no existen
  `frontend/dist` ni `frontend/node_modules` (sin playwright
  local); la preview (`editor_bevy::preview_runtime::start_engine`,
  `#[cfg(wasm32)]`) exige build wasm + dev server + Chromium.
  Método TASK-204 (spec + Chromium cacheado) no reutilizado por
  coste desproporcionado en paralelo con otros workers.
- Probado en su lugar: autoría desde vacío → `runtime.launch/step`
  WIN → reinicio de servidor → `open` (sesión nativa) → relaunch
  con snapshot inicial idéntico (test
  `hop_pickups_authored_from_empty_wins_and_reopens`).
- Nota heredada forest D5: la preview registra el sistema de
  outcome pero sin totales por escena ni HUD; sin cámara.
- Severidad: n/a (entorno) + MEDIA (D5).

## CD6 — El pickup se cobra un tick después del solape

- Observable en las tres escenas: el jugador solapa el pickup en
  el tick T (posición pre-movimiento del sistema de pickup) y el
  `score` sube en T+1 (p. ej. hop-pickups: llegada x=60 en tick 3,
  score 1/2 en tick 4). Mismo comportamiento documentado en el
  test de TASK-201; no es un defecto nuevo, pero todo guion
  analítico debe contar el tick de cobro, no el de llegada.
- Severidad: BAJA (observabilidad).

## CD7 — OpenSandbox: composición por `scene.save`, no por entidad

- El puente JS inyectado por `editor-code-mode` (TASK-195) expone
  `sceneCreate/sceneSave/sceneGet/inspect/discover/describe`; el
  programa versionado guarda el documento completo y valida por
  `inspect`. Las ops granulares (`entity.create`,
  `component.set_field`, presentes en la allowlist derivada) no se
  ejercitaron dentro del sandbox: la autoría entidad a entidad
  desde vacío es la vía SDK persistente (`build_demo.py`, 30 ops).
  Ambas vías producen escenas jugadas hasta WIN con `play-scene`.
- Severidad: BAJA (superficie pública) — documentado como límite
  de la vía ejecutada, no como PASS de la otra.
