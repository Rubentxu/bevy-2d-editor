# TASK-145 — Playtest independiente de la demo de plataformas

Fecha: 2026-12-16. Rol: researcher, solo lectura sobre producto y demo.
Base probada: worktree aislado en commit `88e58c3` (incluye `examples/demo-plataformas/`).
Artefactos de esta sesión: solo en `/tmp/demo-plataformas/playtest/` (sondas, capturas,
perfil de navegador desechable, logs). Cero commits. Cero ediciones de producto o de escena.

## Entorno y método de ejecución

- Editor servido con Vite dev en el worktree, Chromium headless 1600x950 (Playwright desde
  `node_modules` del repo padre). Render WebGL por SwiftShader (CPU, sin GPU): cualquier
  cifra de FPS o latencia es del entorno software y no representa hardware real.
- `frontend/node_modules` no existe en el worktree aislado: se enlazó por symlink desde el
  padre (mismo `package.json` en el commit base) y se retiró al terminar.
- El WASM del padre (HEAD `88e58c3`, árbol tracked limpio, build 2026-12-16 15:26) se copió
  a `frontend/src/wasm/` del worktree (directorio gitignored, 271 MB) y se retiró al terminar.
  El symlink directo daba 403 en Vite (`@fs` fuera de `fs.allow`): mismo roce de entorno que
  el constructor registró como F-ENT-2.
- Capturas de canvas por CDP tardan ~6-7 s por disparo en SwiftShader: artefacto de medida,
  no del producto. Las comparaciones de posición usan centroides de píxeles azules del jugador.

## Conocimiento previo declarado (antes del primer intento)

Leído antes del primer contacto con el navegador:

- `README.md` raíz (quickstart `just setup && just dev`, URL) — necesario para arrancar.
- `examples/demo-plataformas/README.md` completo, porque la misión ordena seguir «la ruta
  que documente su README». Esto **contamina** el primer intento en un punto: la sección
  «Controls — honest status» ya anticipaba que el teclado no mueve al jugador en Play.
  Lo registro como conocimiento previo; aun así, todas las acciones del primer intento
  fueron las obvias de una persona nueva (Load Project, paleta, Play, flechas, WASD, Space)
  y la evidencia de inmovilidad se midió de forma independiente (centroide exacto).

No leído antes de completar el primer intento de apertura + juego:

- `examples/demo-plataformas/FRICTION.md` (leído solo al empezar la fase asistida).
- Ningún código fuente, specs ni contenido del JSON de la escena.
- Las firmas del puente (`load_scene_json(json)` etc.) se descubrieron por introspección
  runtime de `window` en el navegador tras agotar la GUI, no leyendo fuentes.
  Ver `probe0-info.json` y `bridge-signatures.json`.

## INTENTO INICIAL (persona nueva, solo lo visible)

Registro cronológico completo en `initial-attempt.log`. Capturas en `captures-initial/`.

1. **Arranque.** `http://localhost:5173/?skip-welcome=1` carga el editor con escena vacía
   «Untitled» y el banner «Welcome to Bevy 2D Editor» igualmente visible pese a
   `skip-welcome=1` (captura `02-welcome-and-empty-editor.png`). Ayudas visibles:
   «+ Create blank scene», «Open Logic Editor», «Dismiss». Ninguna menciona abrir proyectos
   de ejemplo del repo.
2. **Primera elección:** botón «Load» de la toolbar (DOM) — sin efecto visible (captura
   `03-after-toolbar-load.png`, idéntica). Esos botones existen en el DOM pero fuera de
   pantalla (verificado después: `getBoundingClientRect` en (-10000,-10000), sonda 8).
3. **Desvío 1:** menú File. Entrada «Load Project Ctrl+O» visible. Al pulsarla, toast
   «Load project failed: project.json not found» sin selector de carpetas ni pista de
   dónde debe vivir ese `project.json` (captura `05-after-file-load-entry.png`).
   Una persona con la carpeta `examples/demo-plataformas/` (que sí contiene
   `project.json`) no tiene forma visible de apuntar a ella.
4. **Desvío 2:** paleta de comandos (Ctrl+K, visible en la barra). «load project» ofrece el
   mismo Load Project (captura `07-palette-load-project.png`). «demo-plataformas» sin
   resultados. «import scene» → «No matching commands or results.»
   (captura `07-palette-import-scene.png`). «open project browser» sí existe
   (captura `07-palette-open-project-browser.png`).
5. **Desvío 3:** Project Browser. Botones «Import asset» e «Import .bsn» visibles
   (capturas `09-project-browser-opened.png`, `11-import-asset-clicked.png`).
   Los PNG de `resources/` se importan uno a uno por el selector real: 7/7 con modal
   «Import Successful … Assign it from a Sprite2D asset field» y OK por imagen.
   El panel ASSETS pasa a «Files 7». Esta ruta **funciona al primer intento**.
6. **Desvío 4:** la misma entrada «Import asset» acepta `.json`; al darle la escena
   `DemoPlataformas.scene.json` abre «Import External Source»
   (Aseprite/LDtk/Tiled, «Import needs: destination path»), no una carga de escena
   (captura `14-scene-json-via-import-asset.png`). Callejón sin salida por GUI:
   **no hay ruta visible para abrir la escena del repo**.
7. **Desvío 5 (asistido, declarado):** carga por el puente documentado en el README de la
   demo: introspección runtime y `window.load_scene_json(<json de la escena>)`.
   La escena aparece: Player, Ground, Platform, Coin, Goal en la jerarquía y en el canvas,
   con los sprites duplicados en Edit (hoja entera: dos jugadores, dos monedas, dos
   banderas; captura `16-seeded-scene-back.png`). Sin guardar, un reload de página pierde
   la escena en silencio (registrado en la sonda 5; coherente con F-01 del constructor).
8. **Chequeo de ayudas antes de jugar:** seleccionar Player muestra el Inspector
   (Transform2D, Sprite2D, sección LOGIC BINDINGS con el asset `lga_recipe_jump` recortado
   como «lga_rec…»; captura `18-player-selected-inspector.png`). El menú Help ofrece
   «Cheat Sheet», «About», «Welcome Tour» (captura `19-help-menu.png`); en el intento
   inicial no abrí el Cheat Sheet (limitación declarada; se abre en la fase asistida).
   **Ninguna ayuda visible en la escena dice qué teclas mueven al jugador.**
9. **Primer Play.** Botón «▶ Play» (esquina superior derecha) claro y al primer intento:
   pasa a «■ Stop», el canvas muestra sprites únicos (clip aplicado), moneda y bandera
   animadas (captura `20-play-start-full.png`). FPS mostrado: `0.00`.
10. **Secuencia de juego intentada de verdad** (tras clic en el canvas para dar foco):
    ArrowRight 1,5 s → Space → ArrowLeft 1,5 s → D 1,5 s → W → ArrowUp → A 1,5 s →
    arrastre del ratón sobre el jugador. Resultado: el jugador no se desplaza ni un píxel
    con ningún input; no hay salto, ni caída, ni límites que probar porque no hay movimiento.
    Lo único que cambia entre capturas son los fotogramas de animación (moneda fina/redonda,
    bandera, parpadeo del jugador). Capturas `21`–`25` en `captures-initial/` y diffs en
    `initial-attempt.log`. Meta, moneda y plataforma inalcanzables jugando.

### Qué funcionó bien al primer intento (inicial)

- Arranque del editor y legibilidad general de paneles (Hierarchy, Assets, Inspector, consola).
- Paleta de comandos: encuentra «Load Project» y «Open Project Browser» al primer intento.
- Importación de imágenes por selector real (7/7), con confirmación explícita por imagen.
- Play/Stop: el cambio de modo se entiende sin ayuda; en Play los clips auto-play se ven
  aplicados (un solo sprite por entidad) y animados.
- Inspector con campos etiquetados («translation x/y», asset del sprite) y jerarquía con
  insignias «Open Logic» descubribles.

## FASE ASISTIDA (FRICTION.md leído; código contrastado; evidencia fina)

Sondas 6–8 en `probes/`, capturas en `captures-assisted/`, registro en `assisted.log`.

### Confirmación en código de las causas del constructor

- **Impulse sin consumidor.** `actuator.apply_impulse` emite el campo `"impulse"`
  (`crates/editor-bevy/src/logic_evaluator.rs:372`). El consumidor de Play
  `apply_actuator_outputs` (`crates/editor-bevy/src/actuator_bus.rs:60`) solo maneja
  translation/rotation/scale/color/animation; el resto cae en `_ => {}` (no-op).
- **Despacho sin evento de teclado.** El único productor de `SensorEvent` en
  `editor-bevy` es el cruce de marcadores de animación
  (`crates/editor-bevy/src/preview_runtime.rs:1585`). `keyboard_state.rs` actualiza el
  estado de teclas cada frame, pero nada emite `SensorEvent` al pulsar: los grafos
  KeyPressed se evalúan al spawnear y nunca se re-dirtyan con el teclado
  (`logic_dispatch.rs`: `mark_bindings_dirty` solo reacciona a `SensorEvent`).
- **Collision/proximity constantes.** `CollisionEvaluator` devuelve siempre `Float(0.0)`
  (logic_evaluator.rs, «Headless preview default: no collision»); `ProximityEvaluator`
  devuelve el campo `distance` del nodo o 999, sin mirar posiciones.
- **Translate sin productor.** `TranslateEvaluator` reenvía un `Vec2` de entrada;
  ningún sensor/controlador produce `Vec2` (Always=Bool, KeyPressed=Action,
  Collision/Proximity=Float). Sin campos editables en GUI no se pudo verificar aquí
  en pantalla (veredicto «sin probar» en GUI para F-10; en código, confirmada).
- **Matiz nuevo de este playtest:** la receta enlazada al Player
  (`crates/editor-bevy/recipes/platformer_jump.json`) solo contiene
  `sensor.key_pressed{key:Space} → gate → apply_impulse{up}`. **No hay nodos de
  movimiento lateral** (ni flechas ni WASD): aunque el despacho funcionara, ArrowRight/D
  no moverían al jugador con este grafo. Para la meta,
  `recipes/proximity_trigger.json` fija `distance:2.0` y compara `< 2.0`: falso siempre,
  además de ser constante.

### Medición fina en Play (sondas 6 y 8)

- Centroide del jugador (píxeles azules del canvas): `cx=239.4` constante en baseline,
  tras ArrowRight 4 s, tras D 4 s, tras ArrowLeft 4 s (bbox idéntico). Con Space ×6 el
  centroide Y oscila 614.1→610.5: es el bob del clip `idle`, no un salto (X intacta).
- `get_logic_activation_events_wasm()` = `[]` en todos los checkpoints (con y sin teclas,
  antes y después de Space).
- Métricas de preview: `{"fps":0.0,"frame_time_ms":0.0}` en Play pese a animar
  (coincide con lo mostrado «FPS 0.00»). FPS real por `requestAnimationFrame` en la
  página: 3.22 fps en Play y 4.49 fps en Edit (SwiftShader; ver caveat de entorno).
- Latencia tecla→siguiente frame medida en página: ~160 ms tras la primera tecla
  (643 ms la primera), coherente con el pacing ~3 fps del render software.
- El botón Play tarda ~2,2 s en voltear a Stop en este entorno (poll cada 150 ms).
- **F-08 confirmado:** Space inmediatamente tras entrar en Play (sin clic en el canvas)
  sale de Play (el botón conserva el foco); captura `34-space-at-play-entry.png`.
  Tras clic en el canvas, Space se mantiene en Play (sin efecto de salto).
- **Cheat Sheet** (Help → Cheat Sheet; captura `31-cheat-sheet.png`): la sección PLAY
  anuncia «Move (gamepad in play mode) — Space + W/A/S/D». Es la única ayuda de controles
  del editor y promete movimiento WASD que la demo no cumple.
- **Open Logic** en la fila del Player abre el modo Logic en «Choose a Recipe /
  No graph open» (captura `32-player-logic-graph.png`), no el grafo ya enlazado:
  la persona no puede ver desde ahí qué teclas escucha su jugador.

### Flujo de vuelta: editar → deshacer → guardar → recargar (sonda 7b)

Verificado contra snapshot y OPFS, no contra el toast (`assisted.log`, capturas `46`–`52`):

1. Editar `translation x` del Player -260 → -240 con commit al salir del campo (Tab):
   snapshot `-240` y el sprite se desplaza +20.0 px exactos en el canvas de Edit.
   Nota: con solo Enter (sin desenfocar, sonda 7 primera pasada) el campo mostraba -240
   pero el canvas no se movía: el commit parece de blur (inferido).
2. Undo con Ctrl+Z y foco fuera del input: snapshot vuelve a -260 y el sprite a su sitio.
3. File → Save Scene: diálogo con nombre (defecto `level_01`); guardando como
   `DemoPlataformas`: `list_scenes() = "DemoPlataformas"`, `project.json` existe en OPFS.
   Sin confirmar ese diálogo, el guardado no ocurre (primera pasada de la sonda 7).
4. Reload de página: la memoria vuelve a «Default Scene» vacía, pero OPFS conserva la
   escena guardada y los 7 ficheros.
5. File → Load Project (GUI): restaura las 5 entidades, posiciones, clips
   (idle/spin/wave) y bindings (`lga_recipe_jump`, `lga_recipe_proximity`) —
   verificado en snapshot y en el campo GUI `translation x = -260`.
   El panel ASSETS pasa a «Scenes 1». **Persistencia real: confirmada.**
   Curiosidad: con la escena cargada sin guardar, el panel ASSETS mostraba «Scenes 0».

## Tabla de hallazgos

Severidad: BLOQUEA (demo imposible) / RODEA (extra work) / MOLESTA.
Estado: observado = visto/medido en esta sesión; inferido = causa deducida del código;
pendiente = no probado aquí.

| ID | Tipo | Sev. | Hallazgo (pasos mínimos) | Evidencia | Estado |
| --- | --- | --- | --- | --- | --- |
| P-01 | Carencia/UX | BLOQUEA | Abrir la demo del repo: File→Load Project da «project.json not found» sin selector; paleta «import scene» sin resultados; Import asset con el JSON abre Import External Source. Solo queda el puente `load_scene_json`. | `captures-initial/05…`, `07-palette-import-scene.png`, `14-scene-json-via-import-asset.png`; `initial-attempt.log` | Observado |
| P-02 | Bug | BLOQUEA | En Play, ArrowRight/Left, D/A/W/Up y Space no desplazan al jugador (centroide X idéntico); arrastre tampoco. Plataforma, moneda y bandera inalcanzables; sin caídas ni límites posibles. | `captures-initial/20…25`; `assisted.log` (centroides, `[]` activaciones) | Observado |
| P-03 | Bug | BLOQUEA | Causa doble del teclado inerte: (a) nadie emite `SensorEvent` al pulsar (solo marcadores de animación); (b) el campo `impulse` no tiene consumidor en Play. | `logic_dispatch.rs`, `preview_runtime.rs:1585`, `actuator_bus.rs:60`, `logic_evaluator.rs:372` | Inferido (código) + observado ([]) |
| P-04 | Carencia (contenido demo) | BLOQUEA | La receta `platformer_jump` enlazada solo escucha Space: no existe grafo de movimiento lateral (flechas/WASD) que una persona pudiera descubrir ni enlazar desde la demo. | `crates/editor-bevy/recipes/platformer_jump.json` | Observado (código) |
| P-05 | Bug | BLOQUEA | Sin detección por posición: `sensor.collision` siempre 0; `sensor.proximity` constante (en la receta de la meta, 2.0 comparado con <2.0). Moneda/meta no detectables ni por solape. | `logic_evaluator.rs` (Collision/ProximityEvaluator); `recipes/proximity_trigger.json` | Inferido (código); solape sin probar (no hay movimiento) |
| P-06 | UX | MOLESTA | Space justo tras entrar en Play sale de Play (foco en el botón Play/Stop). Clic en canvas lo evita. | `captures-assisted/34-space-at-play-entry.png` | Observado (=F-08) |
| P-07 | UX | MOLESTA | El Cheat Sheet anuncia «Move (gamepad in play mode) Space + W/A/S/D» y nada de eso mueve al jugador de la demo; ninguna ayuda in-scene documenta teclas. | `captures-assisted/31-cheat-sheet.png` | Observado |
| P-08 | UX | MOLESTA | «Open Logic» del Player abre «Choose a Recipe / No graph open» en vez del grafo enlazado: no se puede inspeccionar qué escucha el jugador. | `captures-assisted/32-player-logic-graph.png` | Observado |
| P-09 | UX | MOLESTA | FPS mostrado 0 y métricas 0.0 en Play animando; rAF real 3.22 fps (software). El estado de rendimiento no es legible. | `assisted.log` (sondas 6 y 8) | Observado (=F-12) |
| P-10 | UX | MOLESTA | Enter en `translation x` no refleja el cambio en canvas hasta salir del campo (commit por blur inferido). | `captures-assisted/41…` vs `46…` | Observado el síntoma; causa inferida |
| P-11 | UX | MOLESTA | Los botones Undo/Save/Load de toolbar existen en el DOM fuera de pantalla (-10000,-10000); las únicas rutas visibles son menús y paleta. | `assisted.log` (bbox sonda 8) | Observado; causa inferida (toolbar oculta) |
| P-12 | UX | MOLESTA | Recargar la página descarta lo no guardado sin aviso (escena puente desaparece; sin diálogo). | `initial-attempt.log` (sonda 5); `assisted.log` (sonda 6) | Observado (=F-01) |
| P-13 | Fricción | MOLESTA | Un modal «Import Successful» (con OK) por cada imagen; sin importación por lotes. | `initial-attempt.log` (7 imports); `captures-initial/13…` | Observado (=F-02) |
| P-14 | UX | MOLESTA | En Edit los sprites enlazados a clip se ven duplicados (hoja entera); el clip solo se aplica en Play. | `captures-initial/16…`, `18…` | Observado (=F-17) |
| P-15 | Carencia | RODEA | File no ofrece Export Scene JSON: extraer la demo a disco exige leer snapshot/OPFS por puente. | `captures-initial/04-file-menu.png` (menú File completo) | Observado (=F-16/F-12 del constructor) |
| P-16 | Positivo | — | Importar PNGs, editar posición (commit+undo), guardar con diálogo y recargar con Load Project funcionan y persisten de verdad (snapshot/OPFS verificados). | `captures-assisted/46…52`; `assisted.log` | Observado |
| P-17 | Positivo | — | En Play los clips auto-play corren (moneda gira, jugador parpadea/bob, bandera ondea). | `captures-initial/20,23`; centroides Y en `assisted.log` | Observado |

## Veredicto por afirmación clave del constructor (TASK-144)

| Afirmación (FRICTION.md / README de la demo) | Veredicto | Base |
| --- | --- | --- |
| `impulse` sin consumidor en Play (F-07a) | Confirmada | Código leído + activaciones `[]` |
| Despacho solo por `SensorEvent` de marcadores; teclado nunca re-dirtya (F-07b) | Confirmada | Único productor en `preview_runtime.rs:1585`; centroides exactos |
| Flechas/D no mueven; Space no salta (pixel-diff 0) | Confirmada | Centroide X/Y idénticos tras holds de 4 s (sonda 6) |
| `collision` siempre 0; `proximity` constante (F-09) | Confirmada | Código; receta meta 2.0 < 2.0 siempre falso |
| Clips auto-play SÍ animan en Play | Confirmada | Frame de moneda y bob Y cambian entre capturas |
| Guardar + reload + Load Project restaura todo | Confirmada | Sonda 7b: snapshot y OPFS tras reload |
| F-08 Space al entrar en Play sale de Play | Confirmada | Sonda 6, captura `34…` |
| F-12 métricas FPS=0 en Play | Confirmada | Display y `get_preview_metrics_wasm` en 0; rAF 3.22 |
| F-01 reload descarta sin guardar en silencio | Confirmada | Escena puente perdida al recargar (sondas 5/6) |
| F-17 sprites duplicados en Edit | Confirmada | Capturas `16…`, `18…` |
| F-16 sin Export Scene JSON en File | Confirmada | Menú File visible completo, captura `04…` |
| F-02 modal por imagen al importar | Confirmada | 7 imports, modal con OK por imagen |
| F-10 `translate` sin campos GUI ni productor Vec2 | Sin probar en GUI; confirmada en código | `TranslateEvaluator` reenvía Vec2; no se abrió el nodo en GUI aquí |
| F-03 importar exige cambio de modo | Sin probar | Importé desde Project Browser; el botón «Import image…» del panel ASSETS en modo Scene no se ejercitó como importador de estos PNG |
| F-11 clic en insignia Open Logic cambia de modo | Parcial | «Open Logic» sí cambia de modo y no abre el grafo (P-08); el mis-click de fila no se reprodujo como tal |
| Matiz nuevo: sin grafo de movimiento lateral en la demo | Observado nuevo | `platformer_jump.json` solo contiene Space |

## Pendiente (no probado en esta sesión)

- FPS y latencia en GPU real (todo lo medido es SwiftShader por CPU).
- Solape jugador–moneda/meta como escenario (imposible sin movimiento; no se forzó por código).
- Grafo desde cero con `actuator.translate` y conexión por arrastre humano (F-10 en GUI).
- Drag de entidades en el canvas en modo Edit (solo se probó drag en Play: sin efecto).
- Welcome Tour y tilesets/capas (fuera del alcance jugable de esta demo).

## Archivos de evidencia

- Registro: este fichero (`PLAYTEST.md`), `initial-attempt.log`, `assisted.log`,
  `probe0-info.json`, `bridge-signatures.json`.
- Sondas Playwright desechables: `probes/probe0_explore.mjs` … `probe8_canvas_lens.mjs`
  (+ `run_probe.sh`, que levanta Vite y la sonda en la misma invocación).
- Capturas: `captures-initial/` (01–25) y `captures-assisted/` (30–54).
- Perfil de navegador desechable con el OPFS de esta sesión: `profile-initial/`.

## Cierre de higiene

- Cero commits. Cero ediciones en producto o en `examples/demo-plataformas/`.
- Al terminar se retiran el symlink `frontend/node_modules` y la copia WASM del worktree
  (artefactos generados de esta sesión); `git status` del worktree queda limpio.

