# TASK-144 Friction diary (live)

Severity: BLOQUEA (demo imposible) / RODEA (extra work) / MOLESTA.

## Pre-investigation (code reading, before browser)
- RODEA expected: `actuator.apply_impulse` (Platformer Jump recipe) submits field "impulse"; Play-mode `apply_actuator_outputs` has no "impulse" arm (unknown field no-op). In Edit preview it adds to `Velocity.linvel`, but no system integrates Velocity into Transform (grep: Velocity only in preview_runtime + tests). Jump recipe likely moves nothing anywhere. Evidence: logic_evaluator.rs:354-373, actuator_bus.rs:100-180, preview_runtime.rs:2937-3070.
- RODEA expected: `actuator.translate` sets ABSOLUTE translation from Vec2 input port, reads no field_values; no sensor/controller outputs Vec2 (Always=Bool, KeyPressed=Action, Collision/Proximity=Float). No way to feed it a movement vector from the catalog. Evidence: logic_evaluator.rs:843-854, logicNodeFields.ts:17.
- RODEA expected: `sensor.collision` always Float(0.0); `sensor.proximity` always Float(field_values.distance or 999) — position-independent stubs. Real collision/proximity detection does not exist in preview. Evidence: logic_evaluator.rs:927-939, 1002-1012.
- RODEA expected: Play dispatch is edge-triggered via SensorEvent; only producer found is animation-marker crossings (preview_runtime.rs:1585). KeyPressed graphs evaluate once at spawn (dirty=true, binding_version=1) and may never re-evaluate on key press. To verify empirically in Play.

## Environment setup (worktree)
- MOLESTA: `frontend/node_modules` absent in isolated worktree; symlinked from parent (package.json/lock identical at base 0cbc53f). Symlink stays untracked; never committed.
- RODEA: symlinked `frontend/src/wasm` -> Vite fs.allow refused the .wasm (outside serving allow list) -> engine never started (120s timeout, console: engine not ready 20000ms loops). Fix: real copy of parent-built wasm (283MB) into worktree (gitignored). Cost ~1 min. Fonts via symlinked node_modules still 403 (cosmetic only).
- MOLESTA: my pid-kill pattern matched own shell (SIGTERM). Use ss/fuser by port instead.

## Método (ux-research, añadido del padre)
- Conocimiento previo declarado: antes del primer contacto con el navegador leí el spec TASK-41 (creación de entidades, Add Component Sprite2D, guardado, RecipePicker) y código de importación/lógica. La importación de PNGs se hizo con controles reales (paleta -> Project Browser -> Import asset -> file input) pero guiada por ese conocimiento: NO fue un primer intento a ciegas.
- Desde aquí: primer intento por sub-tarea usando solo lo visible (menús/botones/ayudas), registrando primera elección y desvío; lo demás se etiqueta INTENTO ASISTIDO.
- Cada fricción lleva principio UX + pregunta falsable. En el informe final: observado / inferido / pendiente.
- Verificar siempre de forma independiente del anuncio de éxito (snapshot/lectura posterior).

## Fricciones retro-etiquetadas (entorno, no producto)
- F-ENT-1 node_modules ausente en worktree | severidad: RODEA | principio: otro (entorno de desarrollo) | falsable: "si el worktree trajera node_modules instalados, el arranque no necesitaría symlink".
- F-ENT-2 symlink wasm fuera de fs.allow -> motor no arranca | RODEA | visibilidad del estado (el error solo aparece en log de Vite, la UI espera en silencio) | falsable: "si la UI mostrara 'WASM failed to load: 403' en vez de esperar 120s, el diagnóstico sería inmediato".

## F-01 Recarga de página descarta entidades sin guardar en silencio
- Paso: crear 5 entidades (probe3) y recargar la página sin guardar (probe4). Esperado: guard o aviso. Real: snapshot vacío al volver, sin diálogo (la guarda TASK-138 cubre cambios de modo/documento dentro de la SPA, no la recarga del navegador).
- Severidad: RODEA (obliga a construir+guardar en una sola sesión) | Principio: control y libertad del usuario + prevención de errores.
- Pregunta falsable: "si page.reload() con cambios sin guardar mostrara el guard de descarte, las 5 entidades no se perderían en silencio".
- Evidencia: probe3 snapshot con 5 entidades; probe4 snapshot0 entities=[] tras reload; capturas 08-player-selected.png, 09-reload-state.png.
- Observado (positivo): crear y renombrar entidades por GUI funciona al primer intento (+ Add Entity, doble clic en nombre). Las entidades nuevas nacen SIN componentes (components=[]): invisibles hasta añadir Transform2D+Sprite2D a mano. Principio en riesgo: reconocimiento antes que recuerdo (nada en la fila sugiere que falta todo). Falsable: "si la fila de una entidad sin componentes mostrara 'sin componentes' o el botón + la autocompletara con Transform+Sprite, el primer intento no produciría una entidad invisible".
- Observado (positivo): el Inspector explica en contexto "Logic bindings on direct entities need an editor.Sprite2D component..." — ayuda en contexto correcta.

## Sub-tarea importar imágenes (INTENTO guiado por conocimiento previo de specs, controles reales)
- Resultado: OK al primer intento. Paleta de comandos -> "Open Project Browser" -> botón "Import asset" -> file input (.png aceptado) -> modal "Import Successful" por imagen. 4 PNGs en ~2s/imagen. Verificación independiente: list_asset_files devuelve los 4 como Texture en resources/. Capturas 03/04/05.
- F-02 Un modal de confirmación por imagen, sin importación por lotes | MOLESTA | diseño estético/minimalista (ruido) + flexibilidad para expertos | falsable: "si aceptar 4 PNGs a la vez en el file picker importara los 4 con un solo OK, el paso no necesitaría 4 rondas de modal".
- F-03 Para importar hay que cambiar de modo (asset-authoring) y volver (mode-context-bar-back-btn) | MOLESTA | reconocimiento antes que recuerdo (el botón "Import image..." del panel ASSETS sí es visible en modo Scene — no probado en primer intento porque llegué por la paleta; pendiente de probar) | falsable: "si 'Import image…' del panel ASSETS importara PNGs en modo Scene, no haría falta el cambio de modo".

## Sub-tarea crear entidades/posicionar/asignar sprite (PRIMER INTENTO visible, conociendo testids de TASK-41)
- Resultado: OK. + Add Entity -> renombrar doble clic -> Add Component -> editor.Transform2D + editor.Sprite2D -> campos translation/scale (field-translation-x/y, field-scale-x/y) -> picker sprite-asset-picker con las 4 imágenes ya importadas (reconocer, no recordar). Verificación: snapshot con valores exactos y captura 13 con la escena renderizada (jugador sobre el suelo, plataforma+moneda, bandera).
- F-04 Cada entidad exige 2 altas de componente + 5 campos tecleados (~35-40s/entidad en Playwright, con esperas de UI) | RODEA (tiempo) | flexibilidad/eficiencia para expertos | falsable: "si al crear una entidad con Sprite2D el editor ofreciera un preset Transform+Sprite con posición arrastrable en el canvas, colocar 5 entidades no exigiría ~20 interacciones de inspector".
- F-05 Posicionar tecleando coordenadas sin referencia visual previa (las entidades sin Transform nacen en origen; hay que adivinar el rango de cámara) | MOLESTA | correspondencia con el mundo real | falsable: "si arrastrar la entidad en el canvas actualizara translation (drag existe para instancias colocadas?), no haría falta teclear coordenadas a ciegas". (Pendiente: probar drag en canvas en modo Scene.)
- Observado: el picker de sprite lista las imágenes importadas — buen reconocimiento antes que recuerdo.

## Sub-tarea lógica de salto (PRIMER INTENTO visible)
- Resultado: OK. Inspector -> sección LOGIC BINDINGS ("No logic binding on this entity") -> "+ Add Logic Binding" -> "CHOOSE A RECIPE" inline -> platformer_jump -> editor.LogicBinding {asset_id: lga_recipe_jump, version: 1} en el snapshot. Capturas 16/17/18.
- F-06 "+ From Recipe" y "Logic State" en la cabecera de Hierarchy no se explican; mi primer intento con locator de texto falló (el botón es hierarchy-create-from-recipe-btn y crea un grafo, no una entidad — el título está en el tooltip) | MOLESTA | correspondencia mundo real / ayuda en contexto | falsable: "si el botón dijera '+ Logic graph from recipe', el primer intento no lo confundiría con crear una entidad".

## Play: teclado, salto, meta (verificado empíricamente, build5/build6/build7)
- F-07 BLOQUEA (parcial): en Play, ArrowRight/KeyD/ArrowLeft no mueven al jugador y Space no salta, con la receta platformer_jump enlazada. Evidencia: diff de píxeles 20->21 = 0 px en el jugador tras 1.5s de ArrowRight; 21->22 = 0 px tras KeyD; crops del jugador idénticos salvo el frame de animación. get_logic_activation_events_wasm = [] en todos los intentos.
  Causa en código (inferido+confirmado en comportamiento): (a) apply_impulse emite field "impulse" y el consumidor de Play (actuator_bus::apply_actuator_outputs) no tiene brazo "impulse" -> no-op; (b) el despacho en Play es edge-triggered por SensorEvent y nadie lo emite ante teclas (solo crossings de animación), así que los grafos KeyPressed se evalúan una vez al spawnear y nunca al pulsar.
  Principio: correspondencia con el mundo real + visibilidad del estado (la receta "Platformer Jump" promete saltar y no pasa nada, sin diagnóstico visible).
  Falsable: "si tras enlazar platformer_jump y pulsar Space en Play el jugador subiera aunque fuera 1 vez, este ítem desaparecería".
- F-08 MOLESTA: Space justo tras entrar en Play sale de Play porque el botón Play/Stop conserva el foco (click en canvas lo resuelve). Evidencia: captura 23 (vuelta a Scene tras Space), mode "Scene" antes de Stop en build5.
  Principio: prevención de errores + control y libertad. Falsable: "si al entrar en Play el foco pasara al canvas, Space no activaría Stop".
- F-09 BLOQUEA (parcial): no hay detección real de coleccionable/meta por posición. sensor.collision -> Float(0.0) siempre; sensor.proximity -> Float(campo distance) constante, independiente de posiciones (logic_evaluator.rs). Proximity enlazada a Goal no produjo activaciones ([] en Play) ni cambio observable al "alcanzarla" (no hay movimiento posible). La meta es visible y animada (bandera ondeando en Play; diff 2979px), pero su "detección" es el stub.
  Principio: correspondencia mundo real. Falsable: "si al solapar jugador y moneda la moneda desapareciera o sonara una señal visible, el coleccionable sería real".
- F-10 RODEA: actuator.translate no tiene campos editables en la GUI ("This node type has no editable fields", captura 45) y ningún sensor/controlador produce Vec2 para su puerto; Always->Translate enviaría Bool(true) que el consumidor ignora. Intento asistido en grafo en blanco: la paleta sí permite añadir nodos (Key Pressed, Translate, Always añadidos por clic, captura 44/45); el arrastre de conexión por ratón sintético no creó aristas en 2 intentos (pendiente de probar con ratón humano).
  Principio: ayuda en contexto (el panel dice que no hay campos, pero no explica de dónde saldría el vector). Falsable: "si Translate ofreciera campos X/Y editables, el grafo de movimiento lateral podría construirse".
- F-11 MOLESTA: clicar la fila del jugador selecciona pero su insignia "L Open Logic" cambia de modo si el clic cae en ella (probe7: aterrizó en RecipePicker). Principio: prevención de errores. Falsable: "si Open Logic ocupara solo su icono y el resto de la fila seleccionara, el clic no cambiaría de modo".
- F-12 MOLESTA: en Play, get_preview_metrics_wasm devuelve fps=0 y frame_time_ms=0 pese a estar animando (el inspector no refleja el Play real). Principio: visibilidad del estado. Falsable: "si el panel Runtime Preview mostrara FPS>0 en Play, el estado sería legible".
- Observado positivo: las animaciones por clips SÍ corren en Play (idle del jugador, spin de moneda, wave de la bandera; diffs de píxeles en cada sprite). Es la única primitiva lógica con efecto visible en Play (SetAnimation/markers tiene consumidor real).
- Observado positivo: guardar con File>Save Scene funciona (toast + list_scenes) y la recarga + Load Project restaura entidades, sprites, clips y bindings (build7). Verificado de forma independiente del toast.
- F-16 INTENTO ASISTIDO (extracción): severidad RODEA | principio: flexibilidad/eficiencia para expertos | falsable: "si File ofreciera Export Scene JSON/PNGs, el proyecto podría commitearse sin leer puentes". Detalle: no hay "Export scene JSON" en el menú File (solo Export Rust). La escena y los PNG se extrajeron leyendo el estado guardado por el editor (get_scene_snapshot + read_asset_file_bytes); los bytes OPFS coinciden por SHA-256 con los PNG fuente. Coste: un script de lectura (~15s). Principio: flexibilidad para expertos. Falsable: "si File ofreciera Export Scene JSON/PNGs, el proyecto podría commitearse sin leer puentes".
- No intentado: tilesets/capas (se usaron entidades con imagen escalada; la pintura de tiles tiene su propia auditoría TASK-140), drag de entidades en canvas para colocarlas (se teclearon coordenadas), grafo desde cero conectado a mano (ver F-10).

- F-17 MOLESTA: en Edit, las entidades con spritesheet se ven duplicadas (la hoja entera: dos jugadores, dos monedas, dos banderas; capturas 28/47). El clip solo se aplica en Play (auto-play) o con Play manual en la sección ANIMATION. Esperado por una persona: ver un solo personaje. Principio: visibilidad del estado + correspondencia con el mundo real. Falsable: "si en Edit el sprite enlazado a clip mostrara solo su primer frame, no habría personajes dobles".
