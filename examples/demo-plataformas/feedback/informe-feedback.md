# TASK-146 — Informe consolidado de feedback: demo de plataformas

Fuentes contrastadas (leídas completas antes de afirmar nada):

- Diario del constructor (TASK-144): `examples/demo-plataformas/FRICTION.md`
  (copia viva en `/tmp/demo-plataformas/FRICTION.md`; la de `examples/` es posterior:
  añade F-16 etiquetado y F-17, que la copia de `/tmp/` no tiene).
- Registro de playtest independiente (TASK-145): `/tmp/demo-plataformas/playtest/PLAYTEST.md`,
  con `initial-attempt.log` y `assisted.log`.
- Artefactos: capturas del constructor en `/tmp/demo-plataformas/build/`,
  del playtest en `/tmp/demo-plataformas/playtest/captures-initial/` y
  `captures-assisted/`, y `examples/demo-plataformas/screenshots/`.
- Contenido de la demo: `examples/demo-plataformas/README.md`,
  `scenes/DemoPlataformas.scene.json`, `logic-graphs/platformer_jump.json` y
  `logic-graphs/proximity_trigger.json`, `project.json`.

Convenciones: los IDs originales se citan como F-xx (constructor) y P-xx (playtest).
El catálogo unificado usa H-xx. Certeza: **OBSERVADO** = visto/medido en uso por
uno o ambos, con captura, log o medición; **INFERIDO** = deducido de código u otra
evidencia sin observación directa del efecto; **PENDIENTE** = no probado por nadie.
Severidad: BLOQUEA (la demo no es jugable o no se puede abrir) / RODEA (trabajo
extra obligado) / MOLESTA. Tipos: fricción de workflow, carencia (capacidad
ausente), bug confirmado, UX-layout-rendimiento.

Nota de numeración: el diario del constructor salta de F-12 a F-16. No existe
ningún F-13, F-14 ni F-15 en ninguna fuente. Este informe no inventa esos IDs.

## 1. Objetivo y método

**Tarea real.** Hacer (constructor) y abrir-jugar (playtest) un plataformas 2D
sencillo con el editor: importar sprites, crear Player/Ground/Platform/Coin/Goal,
posicionarlos, enlazarles animaciones y lógica (salto, movimiento, recogida de
moneda, meta), guardar, recargar y jugar con el teclado en modo Play hasta
alcanzar la moneda y la bandera.

**Método por fases (así lo declararon ambas sesiones).**

| Fase | Constructor (TASK-144) | Playtest (TASK-145) |
|---|---|---|
| Apertura del editor | Guiada por conocimiento previo (spec TASK-41 leída antes del primer contacto) | Primer intento a ciegas salvo README raíz y README de la demo |
| Importar imágenes | Controles reales, guiado por conocimiento previo: INTENTO ASISTIDO, no a ciegas | Primer intento visible vía Project Browser: 7/7 OK |
| Crear entidades / componentes / posiciones | PRIMER INTENTO visible (solo lo visible; conocía testids de TASK-41) | No construyó desde cero; recibió la escena del repo por puente |
| Lógica (receta de salto) | PRIMER INTENTO visible desde el Inspector | Inspección de la receta ya enlazada, sin crearla |
| Abrir la demo del repo en frío | No probado: construyó la escena y la sembró por puente | PRIMER INTENTO visible: falló por GUI, logró abrirla por puente (asistido) |
| Jugar en Play | Verificación empírica (build5/6/7): diffs de píxeles, activaciones `[]` | Primer intento (centroides) + fase asistida con FRICTION.md ya leído |
| Editar → deshacer → guardar → recargar | Verificado (toast + `list_scenes` + snapshot tras reload) | Verificado contra snapshot y OPFS, sonda 7b |

**Contaminación declarada (afecta a qué cuenta como "primer intento").**

- Constructor: leyó el spec TASK-41 (creación de entidades, Add Component
  Sprite2D, guardado, RecipePicker) y código de importación/lógica **antes** del
  primer contacto con el navegador. La importación de PNGs fue con controles
  reales pero guiada: no fue un primer intento a ciegas. Desde la sub-tarea de
  entidades se autoimpuso "solo lo visible".
- Playtest: leyó completo el README de la demo **antes** del primer intento
  (la misión ordenaba seguir la ruta que documenta su README). Esto contamina
  un punto: la sección "Controls — honest status" ya anticipaba que el teclado
  no mueve al jugador. Aun así midió la inmovilidad de forma independiente
  (centroide exacto, holds de 4 s) y no había leído FRICTION.md ni código antes
  del primer intento de apertura + juego.
- Ambas sesiones son Playwright con Chromium headless y WebGL por SwiftShader
  (CPU): el arrastre con ratón es sintético y los FPS son del software rendering,
  no de GPU real. Toda afirmación sobre drag humano queda PENDIENTE (§6).
- Verificación independiente del anuncio de éxito en ambos casos: snapshot del
  escenas, OPFS, `list_scenes`, diffs de píxeles y centroides — nunca solo el toast.

**Contraste entre fuentes antes de afirmar.** El playtest dedicó una tabla de
veredictos a las afirmaciones del constructor (PLAYTEST.md, "Veredicto por
afirmación clave"). Este informe la cruza con el diario completo y marca en cada
hallazgo si ambos coinciden, discrepan o uno no probó lo que otro afirma.

## 2. Qué fue FÁCIL y funcionó al primer intento

Todo lo siguiente tiene evidencia en al menos una fuente con captura, log o
medición; se indica quién lo observó.

1. **Importar imágenes PNG a través del Project Browser.** Paleta de comandos →
   "Open Project Browser" → "Import asset" → selector real de ficheros → modal
   "Import Successful" por imagen. Constructor: 4 PNGs, ~2 s/imagen, verificado
   con `list_asset_files` (capturas `build/03,04,05-*.png`). Playtest: 7/7 al
   primer intento, panel ASSETS pasa a "Files 7"
   (`captures-initial/09,11,13-*.png`, `initial-attempt.log`). Es la ruta que
   mejor funcionó en ambas sesiones. (El modal por imagen es F-02/H-09.)
2. **Crear y renombrar entidades.** "+ Add Entity" y doble clic en el nombre
   funcionaron al primer intento (constructor, probe3; `build/08-player-selected.png`).
   Matiz en H-16: la entidad nace sin componentes e invisible.
3. **Añadir componentes y asignar sprite por picker.** Add Component →
   `editor.Transform2D` + `editor.Sprite2D`, campos etiquetados
   (`field-translation-x/y`, `field-scale-x/y`), y el picker de sprite lista las
   imágenes ya importadas: reconocer, no recordar (constructor,
   `build/10-add-component-menu.png`, `11-sprite2d-added.png`,
   `13-scene-built.png`). El playtest confirma que los campos etiquetados y el
   asset del sprite se leen bien en el Inspector (`captures-initial/18-*.png`).
4. **Enlazar la receta de salto desde el Inspector (solo constructor).** Sección
   LOGIC BINDINGS → "+ Add Logic Binding" → "CHOOSE A RECIPE" inline →
   `platformer_jump` → `editor.LogicBinding {asset_id: lga_recipe_jump}` en el
   snapshot, al primer intento (`build/16,17,18-*.png`). El playtest no creó
   bindings: inspeccionó los ya sembrados.
5. **Entrar y salir de Play se entiende sin ayuda.** El botón "▶ Play" pasa a
   "■ Stop", y en Play los clips auto-aplicados se ven como un solo sprite por
   entidad (ambos: `build/20-play-start.png`; `captures-initial/20-play-start-full.png`).
6. **Las animaciones por clips sí corren en Play.** Idle del jugador, spin de la
   moneda y wave de la bandera cambian entre fotogramas (ambos: diffs de píxeles
   del constructor, `build/crops/`; centroides Y y capturas del playtest,
   `captures-initial/20,23`, `assisted.log`). Es la única primitiva lógica con
   efecto visible en Play en la demo.
7. **Editar una posición con commit, deshacer, guardar y recargar.**
   - Playtest (sonda 7b): `translation x` -260 → -240 con commit al salir del
     campo mueve el sprite +20.0 px exactos; Ctrl+Z restaura -260; File → Save
     Scene con diálogo (nombre por defecto `level_01`; guardado como
     `DemoPlataformas`) deja `list_scenes() = "DemoPlataformas"` y `project.json`
     en OPFS; tras reload, File → Load Project restaura las 5 entidades,
     posiciones, clips y bindings, verificado en snapshot y en el campo GUI
     (`captures-assisted/46…52`, `assisted.log`).
   - Constructor: File → Save Scene funciona (toast + `list_scenes`) y
     reload + Load Project restaura entidades, sprites, clips y bindings
     (build7, `build/27-reloaded-restored.png`). La persistencia es real.
8. **La paleta de comandos encuentra comandos conocidos al primer intento.**
   El playtest encontró "Load Project" y "Open Project Browser" por la paleta
   (`captures-initial/07-palette-*.png`), aunque "import scene" no resolvió a
   nada (ver H-03).
9. **Ayuda en contexto puntual del Inspector.** El texto "Logic bindings on
   direct entities need an editor.Sprite2D component…" explicó un requisito en
   el momento justo (constructor, F-01 positivo). Las insignias "Open Logic" de
   la jerarquía son descubribles (playtest, intento inicial), aunque su destino
   es incorrecto (H-13).

## 3. Catálogo completo de hallazgos

### H-01 — En Play, el teclado no mueve ni hace saltar al jugador (F-07 / P-02, P-03, P-04)

- Tipo: bug confirmado. Severidad: **BLOQUEA**.
- Principio UX: correspondencia con el mundo real + visibilidad del estado. La
  receta "Platformer Jump" promete saltar y no pasa nada, sin diagnóstico visible.
- Evidencia: constructor, diff de píxeles 20→21 = 0 px tras 1.5 s de ArrowRight y
  21→22 = 0 px tras KeyD, crops idénticos salvo el frame de animación
  (`build/20…25`, `examples/demo-plataformas/screenshots/play-after-arrow-right.png`
  idéntica a `play-start.png`). Playtest independiente: centroide del jugador
  `cx=239.4` constante (bbox idéntico) tras ArrowRight 4 s, D 4 s y ArrowLeft 4 s;
  Space ×6 solo oscila Y 614.1→610.5 (el bob del clip `idle`, no un salto);
  arrastre de ratón también sin efecto; `get_logic_activation_events_wasm() = []`
  en todos los checkpoints (`captures-initial/21…25`, `assisted.log` sondas 6 y 8).
- Causa (confirmada en código por ambas sesiones): (a) `actuator.apply_impulse`
  emite el campo `"impulse"` (`logic_evaluator.rs:372`) y el consumidor de Play
  `apply_actuator_outputs` (`actuator_bus.rs:60`) no tiene brazo para ese campo:
  cae en no-op; en Edit solo acumula en un `Velocity` que ningún sistema integra
  en `Transform` (tampoco hay gravedad). (b) El despacho en Play es
  edge-triggered por `SensorEvent` y el único productor en `editor-bevy` es el
  cruce de marcadores de animación (`preview_runtime.rs:1585`):
  `keyboard_state.rs` actualiza el estado de teclas pero nadie emite
  `SensorEvent` al pulsar, así que los grafos KeyPressed se evalúan una vez al
  spawnear y nunca al pulsar (`logic_dispatch.rs`: `mark_bindings_dirty` solo
  reacciona a `SensorEvent`).
- Matiz nuevo del playtest (P-04), **discrepancia con la atribución causal del
  constructor**: la receta enlazada (`recipes/platformer_jump.json`) solo
  contiene `sensor.key_pressed{Space} → gate → apply_impulse{up}`. No hay
  ningún nodo de movimiento lateral (flechas ni WASD): aunque el despacho
  funcionara, ArrowRight/D seguirían sin mover al jugador con este grafo. El
  constructor atribuyó la inmovilidad lateral solo a (a)+(b); el contenido de la
  receta es una tercera causa independiente. Ambas atribuciones son compatibles
  y las tres causas hay que arreglar para que el juego responda.
- Consecuencia para quien intenta hacer un plataformas: la escena se ve jugable
  (jugador, suelo, plataforma, moneda, bandera animadas) pero ninguna tecla
  desplaza al personaje; plataforma, moneda y meta son inalcanzables; no se
  pueden probar caída, límites ni salto. La demo, como juego, no funciona.
- Certeza: **OBSERVADO por ambos** (dos métodos de medición distintos: diff de
  píxeles y centroide). Causas (a) y (b): INFERIDO de código + observado (`[]`).
  P-04: OBSERVADO en el JSON de la receta.
- Acuerdo: **coinciden** en el síntoma y en las causas (a) y (b); el playtest
  añade la causa (c) de contenido que el constructor no señaló.

### H-02 — No existe detección posicional de moneda/meta (F-09 / P-05)

- Tipo: bug confirmado + carencia. Severidad: **BLOQUEA** (parcial: la meta es
  visible y animada, pero nada la detecta).
- Principio UX: correspondencia con el mundo real ("tocar la moneda la recoge").
- Evidencia/causa: `sensor.collision` devuelve siempre `Float(0.0)` y
  `sensor.proximity` devuelve el campo `distance` del nodo o 999, sin mirar
  posiciones ni entidades objetivo (`logic_evaluator.rs`, CollisionEvaluator y
  ProximityEvaluator). La receta de la meta (`recipes/proximity_trigger.json`)
  fija `distance: 2.0` y compara `< 2.0`: falso siempre, además de constante.
  Empíricamente: activaciones `[]` en Play (ambos) y ningún cambio observable;
  la bandera sí ondea en Play (diff 2979 px, constructor).
- Consecuencia: aunque el jugador se moviera, recoger la moneda o llegar a la
  bandera no produciría ninguna señal: no hay coleccionables ni meta reales.
- Certeza: comportamiento OBSERVADO (sin activaciones, ambos); implementaciones
  stub INFERIDAS de código y confirmadas por lectura de ambos; el escenario
  "solapar jugador y moneda" queda **PENDIENTE** porque sin movimiento no se
  pudo provocar (el playtest declara que no lo forzó por código).
- Acuerdo: **coinciden**. El playtest aporta el detalle `2.0 < 2.0` de la receta.

### H-03 — No hay ruta visible por GUI para abrir la demo del repo (P-01; roza F-16)

- Tipo: carencia (capacidad ausente). Severidad: **BLOQUEA** para una persona
  nueva que quiere abrir `examples/demo-plataformas/`.
- Principio UX: reconocimiento antes que recuerdo + ayuda en contexto (ninguna
  superficie dice dónde debe vivir `project.json` ni cómo apuntar a la carpeta).
- Evidencia (solo playtest, primer intento): File → Load Project da toast
  "Load project failed: project.json not found" sin selector de carpetas
  (`captures-initial/05-after-file-load-entry.png`); la paleta con "demo-plataformas"
  no da resultados y "import scene" responde "No matching commands or
  results." (`07-palette-import-scene.png`); dar la escena
  `DemoPlataformas.scene.json` al botón "Import asset" abre "Import External
  Source" (Aseprite/LDtk/Tiled, pide destination path), no una carga de escena
  (`14-scene-json-via-import-asset.png`). La escena solo entró por el puente
  `window.load_scene_json(<json>)`, descubierto por introspección runtime tras
  agotar la GUI (sondas 4a/4b). El propio README de la demo reconoce que "There
  is no 'Import scene JSON' menu entry today".
- Consecuencia: quien recibe la carpeta del repo no puede abrirla siguiendo
  lo visible; necesita saber el nombre del puente JS y su firma, es decir,
  conocimiento de programador, no de usuario del editor.
- Certeza: **OBSERVADO por el playtest**. El constructor **no probó la apertura
  en frío**: construyó la escena desde cero y la sembró por puente, así que
  nunca se enfrentó a este callejón. No es contradicción: es cobertura distinta.
  El constructor sí observó la cara de exportación de este problema (H-04).

### H-04 — File no ofrece Export Scene JSON (F-16 / P-15)

- Tipo: carencia. Severidad: RODEA.
- Principio UX: flexibilidad y eficiencia para expertos.
- Evidencia: el menú File completo (New/Save/Save As/Load Project/Export Rust)
  no incluye exportar la escena a JSON (`captures-initial/04-file-menu.png` en
  el playtest; el constructor lo registró como F-16). La demo llegó a disco
  leyendo el estado guardado por el editor (`get_scene_snapshot` +
  `read_asset_file_bytes`); los bytes OPFS coinciden por SHA-256 con los PNG
  fuente. Coste: un script de lectura (~15 s).
- Consecuencia: el proyecto construido en la GUI no se puede commitear ni
  compartir como fichero sin leer puentes internos.
- Certeza: **OBSERVADO por ambos**.
- Acuerdo: coinciden.

### H-05 — Recargar la página descarta lo no guardado en silencio (F-01 / P-12)

- Tipo: bug confirmado (pérdida de datos). Severidad: RODEA (obliga a construir
  y guardar en una sola sesión; en una recarga real pierde trabajo).
- Principio UX: control y libertad del usuario + prevención de errores.
- Evidencia: constructor, probe3 crea 5 entidades y probe4 recarga sin guardar:
  snapshot vacío al volver, sin diálogo (`build/08-player-selected.png`,
  `09-reload-state.png`). Playtest: la escena cargada por puente desaparece al
  recargar, registrado en sonda 5 (`initial-attempt.log`) y sonda 6
  (`assisted.log`); tras guardar sí persiste en OPFS (paso 4 de la sonda 7b).
- Causa señalada por el constructor (INFERIDA): la guarda TASK-138 cubre cambios
  de modo/documento dentro de la SPA, no la recarga del navegador (`page.reload()`
  con cambios sin guardar no muestra ningún guard).
- Consecuencia: un F5 accidental (o un crash del navegador) borra la sesión de
  construcción sin aviso ni recuperación.
- Certeza: **OBSERVADO por ambos**.
- Acuerdo: coinciden.

### H-06 — `actuator.translate` inutilizable: sin campos GUI y sin productor Vec2 (F-10)

- Tipo: carencia. Severidad: RODEA (BLOQUEA la vía alternativa de movimiento:
  si el salto no funciona, Translate era el otro camino y tampoco sirve).
- Principio UX: ayuda en contexto (el panel dice que no hay campos, pero no
  explica de dónde saldría el vector).
- Evidencia: constructor, intento asistido en grafo en blanco: la paleta añade
  nodos por clic (Key Pressed, Translate, Always; `build/44-two-nodes.png`) pero
  Translate muestra "This node type has no editable fields"
  (`build/45-after-drag.png`); `TranslateEvaluator` reenruta un `Vec2` de entrada
  que ningún sensor/controlador produce (Always=Bool, KeyPressed=Action,
  Collision/Proximity=Float). Always→Translate enviaría Bool(true), ignorado.
- Consecuencia: no se puede construir un grafo de movimiento lateral desde cero
  con el catálogo actual; el usuario no tiene ninguna ruta completa a movimiento.
- Certeza: constructor **OBSERVADO en GUI** (captura 45). Playtest: **sin probar
  en GUI** (no abrió el nodo), confirmada solo en código. El arrastre sintético
  de conexión no creó aristas en 2 intentos del constructor: **PENDIENTE** de
  ratón humano (§6).
- Acuerdo: coinciden en código; **discrepan en cobertura**: solo el constructor
  ejercitó la GUI de este nodo.

### H-07 — Cada entidad exige 2 altas de componente + ~5 campos tecleados (F-04)

- Tipo: fricción de workflow. Severidad: RODEA (tiempo).
- Principio UX: flexibilidad y eficiencia para expertos.
- Evidencia: constructor, ~35–40 s por entidad en Playwright con esperas de UI
  (Add Component ×2, translation/scale, picker de sprite) para 5 entidades
  (`build/10,11,12-*.png`, `13-scene-built.png`).
- Consecuencia: montar un nivel de 5 entidades cuesta ~200 interacciones de
  Inspector; escalar a niveles reales multiplica ese coste. No hay preset
  "Transform+Sprite" ni duplicado rápido observado.
- Certeza: **OBSERVADO por el constructor**. El playtest no construyó entidades:
  **no probado** por él. Sin contradicción.
- Pregunta falsable del constructor: "si al crear una entidad con Sprite2D el
  editor ofreciera un preset Transform+Sprite con posición arrastrable en el
  canvas, colocar 5 entidades no exigiría ~20 interacciones de inspector".

### H-08 — Posicionar tecleando coordenadas a ciegas; drag en Edit sin probar (F-05)

- Tipo: fricción de workflow. Severidad: MOLESTA.
- Principio UX: correspondencia con el mundo real (sin referencia visual previa:
  las entidades sin Transform nacen en origen y hay que adivinar el rango de cámara).
- Evidencia: constructor tecleó translation/scale de las 5 entidades sin
  referencia previa (`build/12-all-fields.json`). El playtest solo probó drag en
  Play (sin efecto, coherente con H-01) y declara el drag de entidades en Edit
  como pendiente; el constructor también lo dejó pendiente.
- Consecuencia: colocar el nivel exige adivinar coordenadas y corregir maleando
  el Inspector, en vez de arrastrar el sprite donde se ve el hueco.
- Certeza: tecleo **OBSERVADO** (constructor); drag en Edit **PENDIENTE**
  (ambos lo declaran no probado). El commit por blur de H-18 agrava este punto.
- Acuerdo: coinciden en lo pendiente; ninguno afirma que el drag en Edit exista
  o no exista.

### H-09 — Un modal de confirmación por imagen, sin importación por lotes (F-02 / P-13)

- Tipo: fricción de workflow. Severidad: MOLESTA.
- Principio UX: diseño estético y minimalista (ruido) + flexibilidad para expertos.
- Evidencia: constructor, 4 rondas de modal "Import Successful"
  (`build/03,04,05-*.png`). Playtest: 7 imports, un modal con OK por imagen
  (`initial-attempt.log`, `captures-initial/13-*.png`).
- Consecuencia: importar un pack de sprites real (decenas de imágenes) se
  convierte en decenas de clics de confirmación sin información.
- Certeza: **OBSERVADO por ambos**.
- Acuerdo: coinciden.

### H-10 — ¿Importar exige cambiar de modo? (F-03)

- Tipo: fricción de workflow alegada. Severidad: MOLESTA (si se confirma).
- Principio UX: reconocimiento antes que recuerdo.
- Evidencia y **discrepancia**: el constructor llegó por la paleta a
  asset-authoring y tuvo que volver con `mode-context-bar-back-btn`; anotó que el
  botón "Import image…" del panel ASSETS sí es visible en modo Scene, pero que
  **no lo probó en primer intento** y lo dejó como pregunta falsable. El playtest
  importó desde el Project Browser (que funciona, §2.1) y declara F-03 **sin
  probar**: no ejercitó el botón "Import image…" en modo Scene como importador
  de estos PNG.
- Consecuencia si fuera cierto: un cambio de modo innecesario en cada importación.
- Certeza: **PENDIENTE**. Ninguna fuente lo observó; la afirmación del
  constructor es una hipótesis razonable, no un hecho. No debe tratarse como
  hallazgo confirmado hasta probarlo (§6).

### H-11 — "+ From Recipe" y "Logic State" no se explican en Hierarchy (F-06)

- Tipo: UX-layout. Severidad: MOLESTA.
- Principio UX: correspondencia con el mundo real / ayuda en contexto.
- Evidencia: constructor, primer intento con locator de texto falló: el botón
  `hierarchy-create-from-recipe-btn` crea un **grafo**, no una entidad, y eso solo
  se sabe por el tooltip. El título no dice qué se crea.
- Consecuencia: quien busca "crear mi lógica desde una receta" pasa de largo o
  pulsa esperando una entidad nueva y obtiene otra cosa.
- Certeza: **OBSERVADO por el constructor**. El playtest no ejercitó la creación
  desde Hierarchy: **no probado** por él.
- Falsable del constructor: "si el botón dijera '+ Logic graph from recipe', el
  primer intento no lo confundiría con crear una entidad".

### H-12 — Space justo tras entrar en Play sale de Play (F-08 / P-06)

- Tipo: bug confirmado (foco). Severidad: MOLESTA.
- Principio UX: prevención de errores + control y libertad del usuario.
- Evidencia: constructor, captura 23 (vuelta a Scene tras Space), mode "Scene"
  antes de Stop en build5 (`build/23-space-immediate.png`). Playtest, sonda 6:
  Space inmediatamente tras entrar en Play sin clic en el canvas sale de Play
  (`captures-assisted/34-space-at-play-entry.png`); tras clic en el canvas,
  Space ya no sale (pero tampoco salta, H-01).
- Consecuencia: el primer salto que una persona intenta nada más dar a Play
  apaga el Play en vez de saltar; la demo parece "roto" antes de empezar.
- Certeza: **OBSERVADO por ambos**.
- Acuerdo: coinciden. El README de la demo documenta el rodeo ("click the canvas
  once"), lo que confirma que es un defecto conocido y no un error de uso.

### H-13 — La insignia "Open Logic": dos síntomas, un mismo origen (F-11 / P-08)

- Tipo: UX-layout. Severidad: MOLESTA.
- Principio UX: prevención de errores (el clic no debería cambiar de modo por
  accidente) y visibilidad del estado (debería verse el grafo enlazado).
- Síntoma A (constructor, F-11): clicar la fila del jugador selecciona, pero si
  el clic cae en la insignia "L Open Logic" cambia de modo (probe7 aterrizó en
  RecipePicker). El área de acierto de la insignia invade el resto de la fila.
- Síntoma B (playtest, P-08): "Open Logic" en la fila del Player abre el modo
  Logic en "Choose a Recipe / No graph open", **no el grafo ya enlazado**
  (`captures-assisted/32-player-logic-graph.png`). La persona no puede ver
  desde ahí qué teclas escucha su jugador — justo la pregunta que H-01 obliga
  a hacerse.
- Certeza: A **OBSERVADO por el constructor**; B **OBSERVADO por el playtest**.
  El playtest declara F-11 solo **parcial**: reprodujo el cambio de modo, no el
  mis-click de fila como tal.
- Acuerdo: **discrepan en el encuadre, no en el hecho**. El constructor lo
  registró como riesgo de mis-click; el playtest muestra que el destino es
  incorrecto siempre, no solo cuando se falla el clic. B es el síntoma más
  grave: inspeccionar la lógica enlazada debería ser posible en un clic.

### H-14 — En Edit, los sprites con clip se ven duplicados (F-17 / P-14)

- Tipo: UX-layout-rendimiento visual. Severidad: MOLESTA.
- Principio UX: visibilidad del estado + correspondencia con el mundo real.
- Evidencia: constructor, la hoja entera (dos jugadores, dos monedas, dos
  banderas; `build/28-player-clip.png`, `47-reopened-from-repo-scene.png`).
  Playtest: dos jugadores/monedas/banderas en Edit tras sembrar la escena
  (`captures-initial/16-seeded-scene-back.png`, `18-player-selected-inspector.png`).
  El clip solo se aplica en Play (auto-play) o con Play manual en ANIMATION.
- Consecuencia: en Edit la escena parece tener entidades duplicadas; colocar
  la plataforma "sobre la moneda" se interpreta mal; la captura
  `examples/demo-plataformas/screenshots/editor-scene.png` heredó el artefacto.
- Certeza: **OBSERVADO por ambos**.
- Acuerdo: coinciden. (La copia vieja de FRICTION.md en `/tmp/` ni siquiera
  incluía F-17: ver §1.)

### H-15 — El FPS mostrado es 0 en Play y las métricas no se alimentan (F-12 / P-09)

- Tipo: UX-layout-rendimiento. Severidad: MOLESTA.
- Principio UX: visibilidad del estado del sistema.
- Evidencia: constructor, `get_preview_metrics_wasm` devuelve fps=0 y
  frame_time_ms=0 en Play animando. Playtest: el panel muestra "FPS 0.00" y
  `get_preview_metrics_wasm()` = `{"fps":0.0,"frame_time_ms":0.0,...}` en todos
  los checkpoints; el FPS real por `requestAnimationFrame` en página es
  3.22 fps en Play y 4.49 fps en Edit (SwiftShader CPU: artefacto de entorno,
  no del producto); latencia tecla→frame ~160 ms tras la primera tecla
  (643 ms la primera), coherente con ese pacing software (`assisted.log`).
- Consecuencia: no se puede saber si Play va fluido o a tirones; un panel que
  dice 0 fps mientras anima destruye la confianza en cualquier cifra.
- Certeza: el 0 mostrado, **OBSERVADO por ambos**. La causa (las métricas no se
  alimentan desde el bucle real) es **INFERIDA**. El rendimiento en GPU real:
  **PENDIENTE** (§6).

### H-16 — Las entidades nuevas nacen sin componentes e invisibles (nota de F-01)

- Tipo: UX-layout. Severidad: MOLESTA (riesgo en el primer uso).
- Principio UX: reconocimiento antes que recuerdo (nada en la fila sugiere que
  falta todo: sin Transform2D + Sprite2D la entidad no se renderiza).
- Evidencia: constructor, las entidades nuevas nacen con `components=[]`.
  El playtest no creó entidades (recibió la escena sembrada): no probado por él.
- Consecuencia: el primer intento puede concluir "Add Entity no funciona"
  porque no aparece nada en el canvas hasta añadir dos componentes a mano.
- Certeza: **OBSERVADO por el constructor**.
- Falsable del constructor: "si la fila de una entidad sin componentes mostrara
  'sin componentes' o el botón + la autocompletara con Transform+Sprite, el
  primer intento no produciría una entidad invisible". El Inspector sí explica
  en contexto el requisito de Sprite2D para bindings (positivo, §2.9), pero eso
  aparece al enlazar lógica, no al crear.

### H-17 — El Cheat Sheet anuncia WASD que la demo no cumple (P-07)

- Tipo: UX-layout (ayuda engañosa). Severidad: MOLESTA.
- Principio UX: ayuda y documentación (la ayuda promete un control inexistente).
- Evidencia: solo playtest, fase asistida. Help → Cheat Sheet, sección PLAY:
  "Move (gamepad in play mode) — Space + W/A/S/D"
  (`captures-assisted/31-cheat-sheet.png`). Nada de eso mueve al jugador
  (H-01/P-04: ni siquiera hay grafo lateral). Ninguna ayuda visible en la
  escena dice qué teclas mueven al jugador (intento inicial, paso 8).
- Consecuencia: la única ayuda de controles lleva a probar exactamente las
  teclas que no funcionan, y "gamepad" queda como promesa sin probar (§6).
- Certeza: **OBSERVADO por el playtest**. El constructor no abrió el Cheat
  Sheet: **no probado** por él.

### H-18 — Enter en `translation x` no refleja el cambio hasta perder el foco (P-10)

- Tipo: UX-layout (feedback de edición). Severidad: MOLESTA.
- Principio UX: visibilidad del estado (el campo dice -240 y el canvas no se mueve).
- Evidencia: playtest, sonda 7 primera pasada: Enter sin desenfocar mostraba
  -240 pero el canvas no se movía (centroide delta 0.0 en `assisted.log` línea
  304); con commit al salir del campo (Tab), snapshot -240 y sprite +20.0 px
  exactos (delta 20.0, línea 672; `captures-assisted/41…` vs `46…`).
- Consecuencia: teclear una coordenada y pulsar Enter parece no hacer nada;
  la persona re-teclea o concluye que el campo está roto. Agrava H-08.
- Certeza: el síntoma, **OBSERVADO** (dos pasadas del propio playtest se
  contradicen en superficie y solo se reconcilian por el blur); la causa
  "commit por blur" es **INFERIDA**, no confirmada en código por ninguna fuente.
- Acuerdo: el constructor no lo registró (él tecleó con esperas de UI que
  incluían desenfoque implícito). Cobertura solo del playtest.

### H-19 — Los botones Undo/Save/Load de la toolbar están fuera de pantalla (P-11)

- Tipo: UX-layout. Severidad: MOLESTA.
- Principio UX: reconocimiento antes que recuerdo (controles invisibles = inexistentes).
- Evidencia: playtest, los botones existen en el DOM en (-10000,-10000)
  (`getBoundingClientRect`, sonda 8, `assisted.log` bbox). Correlato conductual
  del intento inicial: el primer clic de la persona fue el botón "Load" de la
  toolbar, sin efecto visible porque está fuera de pantalla
  (`captures-initial/03-after-toolbar-load.png`, idéntica a la anterior).
  Las únicas rutas visibles son menús y paleta.
- Consecuencia: guardar/deshacer/cargar no se descubren por la toolbar; hay
  que saber que viven en File/Edit o en la paleta.
- Certeza: el síntoma **OBSERVADO**; la causa (toolbar oculta por diseño o por
  defecto de layout) **INFERIDA**: ninguna fuente leyó ese CSS/TSX.
- Acuerdo: el constructor nunca pulsó la toolbar (llegó por paleta y menús):
  **no probado** por él. Sin contradicción.

### H-20 — `?skip-welcome=1` no oculta el banner de bienvenida (P-01 paso 1)

- Tipo: UX-layout menor. Severidad: MOLESTA (baja).
- Principio UX: control y libertad del usuario (un parámetro pedido y no obedecido).
- Evidencia: playtest, `http://localhost:5173/?skip-welcome=1` carga con el
  banner "Welcome to Bevy 2D Editor" igualmente visible
  (`captures-initial/02-welcome-and-empty-editor.png`), con ayudas que no
  mencionan abrir proyectos de ejemplo.
- Certeza: **OBSERVADO por el playtest**. El constructor usó la misma URL y no
  lo registró. Menor, pero es la primera superficie que ve una persona nueva y
  empuja el error de H-03/H-19 (ninguna pista de dónde abrir nada).

### H-21 — El contador "Scenes 0" con una escena cargada sin guardar (P-16 nota)

- Tipo: UX-layout menor. Severidad: MOLESTA (baja).
- Principio UX: visibilidad del estado (el panel contradice la jerarquía).
- Evidencia: playtest, flujo de vuelta sonda 7b: con la escena cargada sin
  guardar por puente, el panel ASSETS mostraba "Scenes 0"; tras guardar y
  recargar con Load Project pasó a "Scenes 1" (`assisted.log`).
- Consecuencia: quien busca su escena en el panel concluye que no se cargó.
- Certeza: **OBSERVADO por el playtest** (una ocurrencia, sin repetir en
  condiciones controladas). El constructor no lo anotó.
- Nota: es el hallazgo con evidencia más débil del catálogo; una sola
  observación sin captura dedicada citada.

### Entorno (no es producto; se excluye del catálogo pero explica el método)

- F-ENT-1: `frontend/node_modules` ausente en el worktree aislado; ambas
  sesiones lo enlazaron por symlink desde el padre (RODEA, entorno de desarrollo).
- F-ENT-2: el symlink a `frontend/src/wasm` recibía 403 de Vite (`fs.allow`) y
  el motor nunca arrancaba (120 s esperando en silencio); solución: copia real
  del WASM del padre (271–283 MB, gitignored). Ambas sesiones hit mismo roce.
  Como principio UX sería visibilidad del estado (el error solo estaba en el
  log de Vite), pero es fricción de entorno de desarrollo, no de usuario final
  del editor. Se registra para no confundirla con hallazgos de producto.

### Resumen de coincidencias entre fuentes

- **Coinciden con doble evidencia independiente**: H-01 (síntoma), H-02, H-04,
  H-05, H-09, H-12, H-14, H-15 (el 0 mostrado). En H-01 el playtest añade la
  causa de contenido (P-04) que matiza la atribución del constructor.
- **Uno observó, el otro no probó** (sin contradicción): H-03 y H-17, H-18,
  H-19, H-20, H-21 y la causa (c) de H-01 (solo playtest); H-06 en GUI, H-07,
  H-08 (tecleo), H-11 y H-16 (solo constructor).
- **Discrepan en encuadre o cobertura**: H-13 (mis-click vs destino siempre
  incorrecto; el playtest declara F-11 solo parcial) y H-10 (afirmación sin
  probar en ambas: el constructor la formula como pregunta falsable y el
  playtest la deja explícitamente sin probar).
- **Ninguna contradicción factual dura**: donde ambos midieron lo mismo
  (centroide vs diff de píxeles; activaciones `[]`), los resultados coinciden.
  La única tensión interna es de medición dentro del playtest (H-18, sonda 7
  vs 7b), reconciliada por el commit-por-blur inferido.

## 4. Las tres mejoras prioritarias

### Prioridad 1 — Que el teclado mueva y haga saltar al jugador en Play (H-01, con H-06 como vía alternativa)

- **Evidencia.** Doble medición independiente de inmovilidad total: diff de
  píxeles 0 px (constructor) y centroide `cx=239.4` constante tras holds de
  4 s de flecha derecha, D e izquierda y Space ×6 solo-bob (playtest);
  `get_logic_activation_events_wasm() = []` en todos los checkpoints. Tres
  causas confirmadas: (a) el campo `"impulse"` no tiene consumidor en
  `apply_actuator_outputs` (`actuator_bus.rs:60`); (b) nadie emite
  `SensorEvent` al pulsar una tecla (único productor:
  `preview_runtime.rs:1585`, marcadores de animación); (c) la receta enlazada
  no contiene movimiento lateral: solo Space (`platformer_jump.json`).
  La vía alternativa, `actuator.translate`, tampoco es construible (H-06:
  sin campos GUI ni productor Vec2).
- **Consecuencia si no se hace.** La demo es una escena animada, no un juego:
  ninguna tecla desplaza al personaje, no hay salto, caída ni límites que
  probar, y plataforma/moneda/meta son inalcanzables. Es el bloqueo que
  convierte todo el resto (coleccionables, meta, sentir el nivel) en
  indemostrable. El testigo nativo fuera del editor
  (`crates/examples-bevy-harness`, citado en el README) no ayuda a quien
  trabaja dentro del editor.
- **Comprobación falsable.** Una persona nueva abre la demo (o construye una
  escena mínima con un sprite y la receta), pulsa Play, hace clic una sola vez
  en el canvas y mantiene ArrowRight (o D) 1 s: el sprite debe desplazarse
  visiblemente hacia la derecha en el canvas (centroide X creciente fotograma
  a fotograma, no solo cambio de frame de animación); al mantener ArrowLeft
  debe volver; al pulsar Space el jugador debe subir del suelo y caer. Si tras
  (a)+(b) solo funciona Space pero no las flechas, queda demostrado que falta
  (c): hay que añadir el grafo de movimiento lateral a la receta/contenido.
  Criterio negativo: si el centroide X no se mueve ni 1 px tras 1 s de hold o
  `get_logic_activation_events` sigue vacío tras pulsar, el arreglo no está.

### Prioridad 2 — Abrir y compartir la demo sin puente JS: ruta GUI de escena + Export JSON (H-03, H-04, H-20)

- **Evidencia.** Primer intento del playtest agotó tres superficies visibles:
  File → Load Project falla con "project.json not found" sin selector
  (`captures-initial/05-*.png`); la paleta no resuelve "demo-plataformas" ni
  "import scene" (`07-palette-import-scene.png`); "Import asset" con el JSON
  abre Import External Source, que no carga la escena
  (`14-scene-json-via-import-asset.png`). Solo funcionó
  `window.load_scene_json(json)` descubierto por introspección. Simétricamente,
  el constructor extrajo la escena a disco leyendo puentes
  (`get_scene_snapshot` + `read_asset_file_bytes`), porque File no ofrece
  Export Scene JSON. El banner inicial tampoco orienta: `?skip-welcome=1` no
  lo oculta y ninguna ayuda menciona proyectos de ejemplo (H-20).
- **Consecuencia si no se hace.** La demo del repo no se puede abrir siguiendo
  lo visible: hace falta saber el nombre y la firma de un puente JS. Y lo
  construido en la GUI no se puede commitear/compartir como fichero. Es el
  bloqueo de entrada: sin esto, las prioridades 1 y 3 ni siquiera se pueden
  probar en frío por una persona nueva.
- **Comprobación falsable.** Una persona sin leer código ni README abre el
  editor, usa solo controles visibles (menús, paleta, panel ASSETS o un
  selector de carpeta/fichero) y en menos de ~2 min ve en la jerarquía las 5
  entidades de `DemoPlataformas` con sus sprites; después guarda con File y
  usa la nueva opción de export para obtener un `*.scene.json` en disco cuyo
  contenido, reimportado en otra sesión limpia, reproduce la escena (snapshot
  con las mismas entidades y posiciones). Si la única ruta sigue siendo
  consola/puente, no está arreglado. Incluye que el error "project.json not
  found" o desaparezca (selector) o explique dónde debe vivir el fichero.

### Prioridad 3 — Detección posicional real de moneda y meta (H-02)

- **Evidencia.** `sensor.collision` siempre `Float(0.0)` y `sensor.proximity`
  constante independiente de posiciones (`logic_evaluator.rs`), activaciones
  `[]` en Play en ambas sesiones, y la receta de la meta compara `2.0 < 2.0`
  (siempre falso) sobre esa constante (`proximity_trigger.json`). La bandera
  ondea (diff 2979 px) pero ninguna señal se dispara al "alcanzarla".
- **Consecuencia si no se hace.** Aunque la Prioridad 1 funcione, el juego
  sigue sin objetivo: tocar la moneda no la recoge y llegar a la bandera no
  completa el nivel. Un plataformas sin coleccionable ni meta detectables no
  demuestra el género que la demo pretende enseñar.
- **Comprobación falsable.** Con el jugador ya móvil (Prioridad 1), una
  persona juega y solapa el sprite del jugador con la moneda: la moneda debe
  desaparecer o emitir una señal visible (y/o registrar una activación en el
  panel de lógica) en ese momento y no antes; al solapar la bandera debe
  ocurrir lo propio con la señal de meta (`player_nearby` o su equivalente
  visible). Control negativo: alejando al jugador sin solapar, no debe
  dispararse ninguna de las dos. Si la señal depende de un campo constante y
  no de la distancia real entre entidades, no está arreglado.

Nota de orden: la Prioridad 3 solo es comprobable tras la 1 (sin movimiento no
hay solape; §6). La 2 es independiente de ambas y es la de menor riesgo técnico
posible (superficie GUI sobre puentes que ya existen), pero se ordena segunda
porque sin juego no hay demo que abrir. Si solo se puede hacer una tarea
primero, es la 1.

## 5. Resto de propuestas, ordenadas por impacto/esfuerzo estimado

Cada propuesta deriva de un hallazgo del catálogo. Formato: título tentativo,
alcance en una frase, criterio de aceptación borrador. El orden es
impacto decreciente con esfuerzo creciente como desempate; no es un plan de
sprints.

1. **El foco entra en el canvas al dar a Play** (H-12; esfuerzo bajo).
   Alcance: al entrar en Play, mover el foco del botón Play/Stop al canvas.
   Aceptación: pulsar Space inmediatamente tras Play (sin clic previo en el
   canvas) ya no sale de Play; se mantiene en Play.
2. **"Open Logic" abre el grafo enlazado y la insignia no roba el clic de fila** (H-13; esfuerzo bajo-medio).
   Alcance: la insignia abre el `LogicBinding` de la entidad en modo Logic y
   su área de acierto queda confinada al icono.
   Aceptación: clic en "Open Logic" del Player muestra su grafo
   `platformer_jump` (no "Choose a Recipe"); clic en el resto de la fila solo
   selecciona.
3. **En Edit, el sprite con clip muestra su primer frame** (H-14; esfuerzo bajo-medio).
   Alcance: aplicar el primer frame del clip enlazado en la vista Edit.
   Aceptación: en Edit se ve un solo jugador/moneda/bandera; en Play siguen
   animando.
4. **Guardar antes de recargar: aviso de cambios sin guardar ante reload** (H-05; esfuerzo bajo-medio).
   Alcance: extender la guarda existente (TASK-138, intra-SPA) a la
   recarga/cierre del navegador (`beforeunload` con dirty flag).
   Aceptación: crear una entidad sin guardar y hacer F5 muestra el aviso y la
   entidad no se pierde en silencio (o se cancela la recarga).
5. **La ayuda de controles deja de prometer WASD y la escena dice sus teclas** (H-17; esfuerzo bajo).
   Alcance: corregir la sección PLAY del Cheat Sheet y añadir los controles
   reales de la demo donde se vean antes de jugar (banner e Inspector).
   Aceptación: ninguna ayuda anuncia una tecla que no mueva al jugador en la
   demo; antes del primer Play se puede leer qué teclas hacen qué. (Si tras la
   Prioridad 1 WASD funciona, la aceptación es que lo anunciado y lo real coinciden.)
6. **El panel Runtime Preview muestra FPS/frame-time reales** (H-15; esfuerzo medio).
   Alcance: alimentar `get_preview_metrics_wasm` desde el bucle de render real.
   Aceptación: en Play animando, el panel muestra FPS > 0 coherente con el
   rAF medido (±tolerancia) y frame_time_ms > 0. Nota: verificar en GPU real
   (§6), porque en SwiftShader cualquier cifra es de entorno.
7. **Commit con Enter en campos numéricos del Inspector** (H-18; esfuerzo bajo-medio).
   Alcance: aplicar el valor en el canvas al confirmar con Enter sin exigir
   perder el foco (o aplicar en vivo mientras se teclea).
   Aceptación: teclear -240 y Enter mueve el sprite en el canvas sin Tab;
   el snapshot y el canvas coinciden antes de desenfocar.
8. **Crear entidad lista para verse: preset Transform+Sprite y estado "sin componentes"** (H-16, H-07; esfuerzo medio).
   Alcance: "+ Add Entity" ofrece/autocompleta Transform2D+Sprite2D o la fila
   marca "sin componentes" hasta añadirlos.
   Aceptación: una entidad recién creada es visible en el canvas o su fila
   dice explícitamente qué le falta; colocar 5 entidades-candidatas exige
   menos interacciones que las ~20 actuales (H-07).
9. **Importación por lotes: un OK para N imágenes** (H-09; esfuerzo medio).
   Alcance: aceptar varios PNGs en el selector con un único resumen/OK final.
   Aceptación: importar los 7 PNG de la demo exige un solo modal final que
   liste las 7 (y no 7 modales).
10. **Toolbar visible o retirada: Undo/Save/Load descubribles** (H-19; esfuerzo bajo si es CSS, medio si es rediseño).
    Alcance: sacar los botones de (-10000,-10000) o eliminarlos del DOM si la
    ruta canónica son menús/paleta.
    Aceptación: todo botón presente en el DOM es visible o no existe; el clic
    en "Load" visible abre lo mismo que File → Load Project.
11. **Drag de entidades en el canvas en modo Edit** (H-08; esfuerzo medio-alto; **previo: probar si ya existe**, §6).
    Alcance: arrastrar el sprite actualiza `translation` en vivo.
    Aceptación: arrastrar al jugador 20 px en Edit deja `translation x`
    aumentado en el equivalente y el Inspector sincronizado; sin arrastrar,
    teclear sigue funcionando. Si el drag ya existiera, esta tarea se reduce a
    descubrirlo (ayuda visible) — por eso la prueba previa es parte del alcance.
12. **Aclarar el botón de Hierarchy que crea grafos** (H-11; esfuerzo bajo).
    Alcance: renombrar "+ From Recipe" a "+ Logic graph from recipe" (o
    equivalente visible sin tooltip).
    Aceptación: un primer intento sin leer tooltips crea un grafo, no una
    entidad, y lo sabe antes de pulsar.
13. **`actuator.translate` con campos editables X/Y y документиado** (H-06; esfuerzo medio; complementa la Prioridad 1).
    Alcance: exponer campos X/Y editables en la GUI y documentar/producir el
    Vec2 de entrada (o retirar el nodo del catálogo visible si no es viable).
    Aceptación: se puede construir por GUI un grafo que mueva lateralmente con
    Translate sin tocar código; el panel explica de dónde sale el vector.
14. **Probar primero si "Import image…" importa en modo Scene sin cambiar de modo** (H-10; esfuerzo de prueba bajo, arreglo si se confirma).
    Alcance: importar un PNG desde el panel ASSETS en modo Scene como primer
    intento.
    Aceptación (de la prueba): o importa sin cambio de modo (cerrar H-10 como
    no-hallazgo) o se abre tarea para que lo haga. Hasta entonces H-10 sigue
    PENDIENTE y no debe estimarse como arreglo.
15. **Respetar `?skip-welcome=1` y orientar la primera pantalla** (H-20; esfuerzo bajo).
    Alcance: ocultar el banner con el parámetro y añadir una acción visible
    para abrir proyectos de ejemplo/demo.
    Aceptación: con `?skip-welcome=1` no hay banner; sin parámetro, la primera
    pantalla menciona cómo abrir la demo del repo.
16. **Contador Scenes coherente con la escena cargada** (H-21; esfuerzo bajo; evidencia débil: confirmar antes de estimar).
    Alcance: reproducir el "Scenes 0" con escena sin guardar y corregir el conteo.
    Aceptación: tras cargar sin guardar, ASSETS refleja la escena presente en
    el mismo instante que la jerarquía.

## 6. Lo que NO se pudo probar (y qué haría falta)

Ninguna de estas afirmaciones debe citarse como hecho: son huecos declarados
por una o ambas fuentes.

1. **Rendimiento en GPU real (FPS, latencia tecla→frame).** Todo lo medido es
   SwiftShader por CPU en Chromium headless (rAF 3.22 fps Play / 4.49 fps
   Edit; latencia ~160 ms). Hace falta: ejecutar el editor con aceleración GPU
   real (hardware del usuario o runner con GPU), repetir holds y medir rAF y
   centroide. Sin esto, H-15 solo afirma "el panel muestra 0", no "el editor
   rinde mal".
2. **Drag humano de conexiones en el grafo de lógica.** El constructor intentó
   el arrastre con ratón sintético dos veces sin crear aristas (H-06) y el
   playtest no lo intentó. Hace falta: una persona (o Playwright con
   trayectorias de ratón humano-equivalentes: hover, pausa, drop preciso)
   conectando dos nodos en un grafo en blanco. Hasta entonces no se sabe si
   conectar arrastrando funciona, falla o exige otro gesto.
3. **Drag de entidades en el canvas en modo Edit.** Ambos lo dejan pendiente
   (solo se probó drag en Play del playtest: sin efecto, por H-01). Hace falta:
   abrir una escena en Edit y arrastrar un sprite con ratón real/sintético
   fino, verificando `translation` en snapshot. Es la prueba previa de la
   propuesta 11 de §5.
4. **Solape jugador–moneda/meta provocado.** Imposible sin movimiento (H-01);
   el playtest declara que no lo forzó por código y el constructor tampoco.
   Hace falta: o la Prioridad 1 arreglada, o teletransportar temporalmente al
   jugador sobre la moneda vía Inspector en Play y observar si existe señal.
   Hasta entonces H-02 se apoya en código + ausencia de activaciones, sin
   escenario de solape observado.
5. **Flujo tileset/capas.** Ni la construcción (constructor lo declara "no
   intentado": usó entidades con imagen escalada) ni el playtest tocaron
   tilesets; existe auditoría separada TASK-140. Hace falta: construir el
   suelo/plataforma pintando tiles y comparar coste/errores con el enfoque de
   entidades escaladas. Este informe no afirma nada sobre tilesets.
6. **Construcción desde cero por persona nueva (segunda réplica).** Solo el
   constructor construyó la escena, y con conocimiento previo declarado de
   TASK-41. Para afirmar que H-07/H-11/H-16 le pasan a "una persona nueva"
   hace falta una réplica sin esa lectura previa. El playtest la sustituyó por
   apertura+juego de la escena existente (H-03).
7. **Welcome Tour y gamepad.** El playtest no abrió el Welcome Tour (fuera del
   alcance jugable); el Cheat Sheet menciona "gamepad in play mode" sin que
   nadie lo probara. Hace falta hardware/pantalla de gamepad y un recorrido
   del tour si se quiere afirmar algo sobre ellos (H-17 se limita a WASD).
8. **Causa del commit por blur (H-18) y de la toolbar oculta (H-19).** Ambas
   son inferencias del síntoma: nadie leyó el handler de campos del Inspector
   ni el CSS/TSX de la toolbar. Hace falta lectura de código dirigida o un test
   que pulse Enter y mida el DOM/snapshot en el mismo gesto. Las propuestas
   de §5 están redactadas contra el síntoma para no asumir la causa.
9. **Importar desde "Import image…" en modo Scene (H-10).** Declarado sin
   probar por ambas fuentes. Hace falta un primer intento limpio con ese botón
   concreto antes de tratar el cambio de modo como hallazgo (propuesta 14).
10. **Comportamiento de la guarda TASK-138 dentro de la SPA y de `skip-welcome`
    en otras condiciones.** El constructor afirma que la guarda cubre cambios
    de modo/documento intra-SPA (inferido del alcance, no probado aquí con un
    cambio de documento); el playtest observó una sola vez el parámetro
    ignorado. Hace falta ejercer ambos caminos si se citan como garantía.
