# Campaña Lumi — ocho niveles (TASK-569 / LUMI-15, draft)

Campaña construida **solo por superficies públicas**: cada nivel es el
fragmento del generador nativo `gen.platformer.fragment` (instalado desde
`kits/`, ruta de TASK-566) más la autoría mínima que el fragmento no trae
—spawn del héroe y puerta `Goal`—. El catálogo es [campana.json](campana.json);
el test `crates/editor-bevy/tests/task569_campaign.rs` regenera cada escena
desde el catálogo y exige igualdad con la escena commiteada, resuelve un
script ganador por nivel (BFS sobre la semántica exacta del tick headless) y
lo juega con el binario real `play-scene`. Modo escritura (regenera escenas,
scripts y WAVs): `TASK569_WRITE=1 bld rust cargo test -p editor-bevy --test task569_campaign`.

## Estructura

| Nivel | Hipótesis (pregunta distinta por nivel) | Seed / params | Resultado `play-scene` |
|---|---|---|---|
| nivel-1 «El despertar (receta encaje)» | baseline TASK-566 completable sin autoría salvo héroe/meta | 17 · pc3 uc3 W800 es60 | `outcome=win score=3/3 ticks=35` |
| nivel-2 «Cinco plataformas» | coste de control con 5 plataformas | 23 · pc5 uc3 W800 es60 | `outcome=win score=3/3 ticks=57` |
| nivel-3 «Travesía ancha» | coste de recorrido a 1200u con 4 semillas | 31 · pc4 uc4 W1200 es60 | `outcome=win score=4/4 ticks=55` |
| nivel-4 «Guardián veloz» | enemigo al doble (120): manda el timing | 41 · pc3 uc3 W800 es120 | `outcome=win score=3/3 ticks=35` |
| nivel-5 «Cosecha» | coste de efectos: 5 recogidas = 5 bursts | 53 · pc3 uc5 W800 es60 | `outcome=win score=5/5 ticks=47` |
| nivel-6 «Paso estrecho» | límite TASK-566: patrulla fuera del suelo (199±150 > 320) | 62 · pc2 uc2 W640 es60 | `outcome=win score=2/2 ticks=30` |
| nivel-7 «Solo suelo» | mínimo procedural: 0 plataformas flotantes | 71 · pc0 uc2 W800 es60 | `outcome=win score=2/2 ticks=36` |
| nivel-8 «El molino final» | integración: W1000, 6 plataformas, guardián a 90 | 83 · pc6 uc4 W1000 es90 | `outcome=win score=4/4 ticks=99` |

(pc = `platform_count`, uc = `pickup_count`, W = `level_width`, es = `enemy_speed`.
Comparativa de coste de render/exportación: **no medida** — la ruta probada es
`play-scene --scene`; exportar BSN existe (TASK-559) pero estas escenas no se
exportaron en esta entrega, así que ese eje de la tarjeta queda nombrado, no cubierto.)

## Encadenado y progreso

No existe transición puerta→siguiente escena dentro del motor (el mismo hueco
que TASK-568 nombró para zonas/portales; `Door`/`LabRule` no corren este
bundle). La cadena vive en [run-campana.mjs](run-campana.mjs): victoria en el
nivel N desbloquea el N+1 como escena separada (jugador reinsertado en su
spawn autorado por `play-scene`), y el progreso se guarda en
[progreso.json](progreso.json) **tras cada nivel**; reejecutar reanuda
(cómo quedó probado: segunda corrida salta los 8 como completados;
`--from nivel-8` reproduce solo ese nivel; un fallo detiene la cadena con el
progreso parcial ya guardado). `--force` reejecuta todo.

## Efectos procedurales

El repo no tenía sistema de partículas. Cableado mínimo y justificado:
`pickup_burst_system` en `gameplay-runtime` (módulo `collision`) — al recoger
una semilla, el sistema de colisión existente spawna 6 fragmentos sprite
sin nombre (velocidad radial determinista 120 px/s, vida 0,4 s, encogido y
desvanecido lineal), registrados en el bundle headless tras
`pickup_collision_system` y en la cadena Play del preview
(`add_preview_gameplay_systems`, gated a Play). Sin `Name`: snapshots,
hash de replay y marcador no los ven. Probado: tests unitarios del runtime y,
sobre el nivel 1 en el App manual, `bursts_on_pickups=3` (vivos en el tick de
cada recogida) y expiración completa a los 8 ticks extra. La visibilidad en
el preview GUI no se capturó en esta entrega (ver límites).

## Audio procedural

Generado con el sintetizador existente `gen.audio.synth` (TASK-226,
`render_audio_sound`): `audio/salto.wav` (preset `jump`, seed 5691, 12392 B),
`audio/recogida.wav` (preset `coin`, seed 5692, 14156 B) y
`audio/victoria.wav` (`coin` 523→1046 Hz, 600 ms, seed 5693, 26504 B), todos
22050 Hz mono. El test los regenera byte a byte y los consume como assets
`AudioSource`/`AudioPlayer` (construcción del testigo TASK-226) disparados por
los eventos observados sobre el nivel 1: `jump_sounds=4 coin_sounds=3 win_sounds=1`.

**Hueco exacto (sin ruta pública en perfiles shipped):** ningún perfil
reproduce estos WAVs al jugar — `gameplay-runtime` no emite eventos de audio,
el build WASM del preview no lleva la feature `audio` de Bevy (decisión
TASK-226 en `crates/editor-bevy/Cargo.toml`) y el stack de `play-scene` no
registra `AudioPlugin`. El cableado evento→sonido existe solo en el App del
test de campaña; la escucha audible es NOT_RUN en headless (misma declaración
que TASK-226).

## Primeros límites encontrados (recorrido)

1. **Puerta inalcanzable en el carril de la última semilla** (primer intento
   de nivel-3, seed 31): el runtime headless no tiene movimiento descendente
   y la patrulla enemiga bloqueaba ese carril; el BFS agotó el espacio sin
   ruta. Regla de autoría resultante: puerta un salto por encima del carril
   de recogida de la semilla más alta (documentada en `campana.json`).
2. **Semilla con offset de carril ≥16 inalcanzable en headless** (primer
   intento de nivel-6, seed 67: pickup en y=`-98`, carriles `-120`/`-80` a
   distancia 22/18 > hitbox 16). En el preview (gravedad, y continuo) sí sería
   alcanzable; en la ruta lane-step no. Semilla cambiada a 62 conservando la
   hipótesis (patrulla fuera del suelo, 199+150 > 320).
3. **Sin transición entre escenas en el motor** (heredado de TASK-568):
   resuelto a nivel campaña con el runner; el hueco en el motor sigue abierto.
4. **Sin audio en ningún perfil jugable** (ver arriba): WAVs + testigo de
   eventos; reproducción en juego queda como hueco nombrado.
5. **GUI Play NO probado**: las escenas se probaron por `play-scene`
   (headless, sin gravedad — el salto es impulso por flanco de subida). En el
   preview real la física integra gravedad y aterrizaje, así que los scripts
   de victoria commiteados no describen esa ruta; jugabilidad GUI de la
   campaña queda NOT_RUN en esta entrega draft.

## Verificación

- `bld rust cargo test -p editor-bevy --test task569_campaign` — 2 tests
  (construcción determinista + win real de los 8 niveles; burst+audio nivel 1).
- `bld rust cargo test -p gameplay-runtime` (+ `-p examples-bevy-harness`,
  `forest_adventure`, `task566_procedural_reduction`, `play_scene_bsn`,
  tests `play_*` del lib) — sin regresiones del cableado del burst.
- `node examples/lumi/campana/run-campana.mjs` — cadena 8/8 con progreso
  guardado; reanudación y `--from` probados en sesión.
