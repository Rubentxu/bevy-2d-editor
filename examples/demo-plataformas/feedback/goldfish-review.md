# Revisión goldfish independiente — Informe de feedback demo de plataformas (TASK-146)

Rol: revisor independiente con contexto nuevo. Solo lectura: sin commits, sin
ediciones de producto, sin ejecución nueva del editor. La misión no es resumir
el informe: es intentar refutarlo contra su propia evidencia citada y contra el
código del repo (worktree aislado, base `c7d9e57`).

Fuentes leídas completas: `informe-feedback.md`, `examples/demo-plataformas/FRICTION.md`
(TASK-144), `/tmp/demo-plataformas/playtest/PLAYTEST.md` (TASK-145), logs
`initial-attempt.log` / `assisted.log`, capturas citadas (verificadas visualmente
cuando se indica) y código citado en cada afirmación. Lo que marco INFERIDO-en-código
es lectura de código sin re-ejecución en esta revisión; lo OBSERVADO en capturas/logs
se verificó mirando el artefacto o la línea del log.

Veredicto en una línea: el síntoma central (H-01) y la mayoría del catálogo se
sostienen, pero la completitud causal de H-01 es falsa (falta una cuarta causa
latente y una quinta de semántica), H-03 está sobre-generalizado (existe ruta GUI
a otro ejemplo), y tres hallazgos menores (H-10, H-19, H-20) no sobreviven a la
lectura de código. El orden top-3 del informe no es el óptimo por dependencia.

## Q1. ¿Son ciertas y completas las tres causas del teclado inerte?

Las tres son ciertas. No son completas.

**(a) `impulse` sin consumidor en Play — CIERTA, literal.**
`submit_actuator_outputs_from_node` emite el campo `"impulse"`
(`crates/editor-bevy/src/logic_evaluator.rs:372`). El consumidor de Play
`apply_single_output` solo tiene brazos `translation/rotation/scale/color/animation`
y cae en `_ => {}` (`crates/editor-bevy/src/actuator_bus.rs:100-180`, cierre en
`:178-179`). Búsqueda en todo `crates/`: ningún otro consumidor del campo
`"impulse"` (el `jump.rs` del harness nativo es otro plugin, no este bus).

**(b) Nadie emite `SensorEvent` con teclas — CIERTA, literal.**
El único `commands.trigger(SensorEvent{...})` en código de producción de
`editor-bevy` es el cruce de marcadores de animación
(`crates/editor-bevy/src/preview_runtime.rs:1585`). `update_keyboard_state` solo
actualiza el `Resource` y el thread-local, sin emitir nada
(`crates/editor-bevy/src/keyboard_state.rs:75-98`), y solo corre en Play
(`preview_runtime.rs:1750-1752`, `run_if(in_play_mode)`). El despacho en Play es
`dispatch_dirty_bindings` gated por `dirty`+`binding_version>0`
(`crates/editor-bevy/src/logic_dispatch.rs:88-110`), y `mark_bindings_dirty`
solo reacciona a `SensorEvent` (`logic_dispatch.rs:44-81`). Extra goldfish: el
`SensorStateCache` de detección de bordes se inicializa como recurso
(`preview_runtime.rs:1698`) pero ningún código de producción lo consulta para
emitir; solo lo usan tests (`crates/editor-bevy/tests/sensor_event_edge.rs`).
La infraestructura de edge-detection quedó cableada a medias: el diseño R2/R3
documentado en `logic_dispatch.rs:12-15` nunca tuvo productor de teclado.

**(c) La receta no tiene grafo lateral — CIERTA.**
`crates/editor-bevy/recipes/platformer_jump.json` y su gemela en
`examples/demo-plataformas/logic-graphs/platformer_jump.json` contienen solo
`sensor.key_pressed{Space} → controller.gate → actuator.apply_impulse{up, force:1.0}`.

**FALTA (d): el gate de la receta nunca pasa el trigger, y el impulso se envía
sin comprobarlo (causa latente, hoy enmascarada).**
`GateEvaluator` lee el trigger de `inputs[1]`
(`logic_evaluator.rs:900-905`, con comentario `inputs[0]=condition, inputs[1]=trigger`).
La receta cablea un único borde hacia el gate (puerto `trigger`), así que
`gather_input_values` entrega un vector de 1 elemento
(`logic_evaluator.rs:281-306`): `inputs.get(1)` es `None` y el gate emite siempre
`Action("")`. El descriptor incluso dice lo contrario: "ignores the condition Bool
input (sensor drives trigger)" (`logic_evaluator.rs:577`). El test T20 enmascara
el desajuste alimentando 2 inputs a mano (`logic_evaluator.rs:2531-2534`) en vez
de evaluar la receta tal cual. Hoy esto no se nota porque el submit de
`apply_impulse` **no comprueba que el trigger haya disparado**: envía el impulso
en cada evaluación, a diferencia de `set_animation`
(`logic_evaluator.rs:408-411`) y `emit_signal` (`:390-400`)
(`logic_evaluator.rs:354-373`). Consecuencia falsable para cualquier arreglo de
(a)+(b): si el arreglo añade la comprobación de trigger copiando el patrón de
`set_animation`, el salto sigue sin funcionar por el gate; si no la añade, el
impulso se dispara una vez al spawnear (evaluación inicial con `dirty=true`,
`binding_version=1`: `preview_runtime.rs:2501-2505`) y en cada re-dirty posterior
(p. ej. un marcador de animación en la misma entidad), sin tecla. El informe no
menciona (d) en ninguna de las dos fuentes ni en el consolidado.

**FALTA (e): semántica de movimiento continuo (integrador/gravedad/despacho por
nivel), sin la cual el criterio de aceptación de la Prioridad 1 es inalcanzable.**
El propio informe cita el hecho de pasada dentro de (a) — en Edit el impulso solo
acumula en `Velocity` (`preview_runtime.rs:3055-3064`) y ningún sistema integra
`Velocity→Transform` (verificado: solo hay inserciones al spawnear,
`preview_runtime.rs:2578` y `:2782`, y el consumidor de preview; cero hits de
`gravity` en `crates/editor-bevy/src` y `crates/editor-model/src`). Pero no lo
cuenta como causa a arreglar, y su prueba falsable exige "centroide X creciente
fotograma a fotograma" durante un hold de 1 s y que el jugador "suba del suelo y
caiga": con despacho edge-only (un hold = 1 evento = 1 evaluación,
`logic_dispatch.rs:14`) y un brazo `impulse` que sume un paso único al transform,
el hold produce un solo paso, no desplazamiento continuo, y sin gravedad no hay
caída. Arreglar (a)+(b)+(c) no basta: hace falta decidir e implementar la
semántica (impulso→velocidad + integrador + gravedad, o evaluación por nivel
para grafos de movimiento). Eso es una decisión de diseño dentro de la tarea,
no un detalle.

¿Sobra alguna de las tres? No. (c) bloquea lo lateral aunque (a)+(b) funcionen;
(a) y (b) bloquean incluso Space. Pero la frase del informe "las tres causas hay
que arreglar" subestima el alcance: son tres causas necesarias y dos requisitos
de corrección adicionales ((d) disparador/gate, (e) semántica continua).

Matiz extra no registrado: en Edit el teclado está igualmente muerto, porque
`update_keyboard_state` solo corre en Play (`preview_runtime.rs:1751`); el
fallback que lee `KeyPressedEvaluator` (`logic_evaluator.rs:875-876`) nunca se
escribe en Edit. Irrelevante para la demo (su promesa es Play), relevante para
acotar el arreglo: si se quiere preview en Edit con teclas, hay que mover el
sistema o escribir el fallback también en Edit.

## Q2. ¿"No hay ruta GUI para abrir la demo del repo" se sostiene?

Para `demo-plataformas`, sí. Como afirmación general sobre ejemplos del repo, no:
hay una ruta GUI que ambos pases por alto, y abre otro ejemplo.

Lo que sí se sostiene:
- File → Load Project es `handleLoad` → `load_project()` sin selector
  (`frontend/src/hooks/useSceneHandlers.ts:641-649`); el motor lee `project.json`
  de la raíz OPFS (`crates/editor-bevy/src/persistence.rs:26`,
  `crates/editor-bevy/src/lib.rs:2316-2318`) y las escenas de
  `scenes/<nombre>.scene.json` (`persistence.rs:53-55`). Sin ficheros sembrados
  en OPFS, el toast "project.json not found" es el resultado correcto del código.
  Captura `05-after-file-load-entry.png` verificada: toast visible, editor vacío.
- La paleta (`frontend/src/hooks/useAppCommandPalette.tsx:115-269`) no tiene
  ningún comando de abrir escena/ejemplo: File solo guarda/carga-proyecto/exporta
  Rust/nueva escena (`:118-142`). "import scene" no puede resolver a nada.

Lo que ambos pases por alto (ruta GUI existente, demo distinta):
- Help → Welcome Tour (`frontend/src/data/menus.ts:400`) y el botón "Take the
  tour" del `WelcomeOverlay` (`frontend/src/components/WelcomeOverlay.tsx:334`)
  abren el `TutorialStepper`, cuyo efecto al abrir dispara automáticamente
  `__loadSampleProject("platformer-minimal")`
  (`frontend/src/components/TutorialStepper.tsx:131-143`), que monta
  `examples/platformer-minimal/` en OPFS vía fetch al dev-server
  (`frontend/src/services/sampleLoader.ts:99-131`) y llama a `load_project()`
  (`TutorialStepper.tsx:112-115`). Es decir: sí existe una ruta 100 % GUI para
  abrir un ejemplo del repo con un plataformas — pero abre `platformer-minimal`,
  no `demo-plataformas`, y el playtest declara explícitamente no haber abierto
  el Welcome Tour (PLAYTEST.md, "Pendiente"; informe §6.7). El informe nunca
  contrasta esta superficie: su H-03/H-20 y su Prioridad 2 describen la
  ausencia como si no hubiera infraestructura reutilizable, cuando el patrón
  `OPFS_FILES` de `sampleLoader.ts:34-68` ya resuelve exactamente este problema
  para el otro ejemplo.

Consecuencia práctica: la Prioridad 2 no necesita un selector de carpetas
genérico (la opción cara). El alcance mínimo correcto es extender el patrón
`sampleLoader` a `demo-plataformas` (con su mapeo `logic-graphs/*.json` →
OPFS `logic_graphs/*.logic.json`, `persistence.rs:77-79`, y sus `resources/*.png`)
y exponerlo donde un humano mira (banner/paleta). El selector genérico de
carpeta proyecto sigue sin existir; eso es un problema mayor y distinto del de
"abrir esta demo".

## Q3. ¿`sensor.collision` siempre 0 / `proximity` constante es literal?

Sí, en todos los contextos del editor que comparten estos evaluadores (Edit,
Play y preview de mundos usan el mismo registro y la misma ruta
`evaluate_logic_binding`). No hay un segundo evaluador ni una fuente de estado:

- `CollisionEvaluator::evaluate` ignora nodo e inputs y devuelve `Float(0.0)`
  (`crates/editor-bevy/src/logic_evaluator.rs:932-939`). El comentario registra
  que el thread-local `COLLISION_STATE` se borró porque ningún sistema lo poblaba
  (`:927-931`, `:1109`).
- `ProximityEvaluator::evaluate` devuelve `field_values.distance` o 999
  (`logic_evaluator.rs:1000-1010`); idem borrado de `PROXIMITY_STATE` (`:995-999`).
- Búsqueda en `crates/`: `sensor.collision`/`sensor.proximity` solo aparecen en
  el registro único (`logic_evaluator.rs:628-639`, `:695-702`), las recetas
  built-in y tests/validación. Ninguna rama por modo (Edit vs Play), ningún
  proveedor en modo mundo. El harness nativo
  (`crates/examples-bevy-harness/src/jump.rs`) tiene física propia y no usa
  estos nodos: no cuenta como contexto donde "funcionen".
- Matiz de precisión que el informe no hace: `proximity` es constante *por
  configuración del grafo*, no por geometría. En la receta de la demo
  (`distance: 2.0` comparado con `< 2.0`,
  `crates/editor-bevy/recipes/proximity_trigger.json:11-24`) el falso es
  permanente, como dice H-02. Pero si una persona edita el campo `distance` a
  1.0, esa misma receta dispararía siempre. El defecto es "el valor no depende
  de posiciones de nadie", no "nunca puede disparar en ninguna configuración".

## Q4. Severidades: ¿bloqueantes inflados o menores infravalorados?

**H-01 BLOQUEA: no inflado.** Doble medición independiente (diff de píxeles del
constructor; centroide `cx=239.4` constante y holds de 4 s del playtest,
`assisted.log:246-263`) más confirmación en código de (a), (b), (d), (e). Los
workarounds razonables dentro del editor fueron intentados: teclas con foco en
canvas, arrastre de ratón en Play, vía `translate` (sin productor Vec2 ni
campos, `logic_evaluator.rs:842-854`). El testigo nativo fuera del editor no es
un workaround para quien trabaja en la GUI, como bien nota el informe.

**H-03 BLOQUEA: correcto para esta demo, inflado en su redacción.** Ver Q2: el
bloqueo es real para `demo-plataformas`, pero existe ruta GUI a
`platformer-minimal` por el Welcome Tour que nadie probó. Un recién llegado que
sigue el tour sí llega a un plataformas de ejemplo; no llega a *esta* demo.

**H-02 BLOQUEA (parcial): correcto.** Código literal (Q3). El escenario de solape
no fue provocado, pero no hace falta: el valor no lee posiciones en ninguna
rama. La severidad "parcial" es honesta.

**Drag humano de conexiones del grafo (§6.2): bien dejado pendiente por el
informe, pero su propuesta 13 lo presupone en silencio.** El código implementa
arrastre con React Flow: handles por puerto
(`frontend/src/components/LogicGraphEditor.tsx:99-109`) y `onConnect` →
`ConnectPorts` (`:386-413`). Captura `build/45-after-drag.png` verificada: los
tres nodos están añadidos y `Translate` muestra "This node type has no editable
fields", pero ninguna arista — coherente con un arrastre sintético fallido
contra handles de ~1 px, no con ausencia de implementación. El fracaso de 2
intentos Playwright es evidencia débil contra el gesto humano. El informe hace
bien en no afirmar nada (§6.2); mal en que la aceptación de §5.13 ("se puede
construir por GUI un grafo que mueva lateralmente con Translate") exige ese
gesto sin listar la prueba humana como prerrequisito.

**Flujo tileset (§6.5): ninguna afirmación, correcto.** La demo se construyó con
entidades escaladas y funcionó hasta donde llega H-01/H-02: tileset no bloquea
esta demo. Dato de código que ninguna fuente registró: el comando de paleta
"Toggle Tileset" está deliberadamente oculto (`paletteHidden: true`) porque la
superficie de pintado solo monta en asset-authoring
(`frontend/src/hooks/useAppCommandPalette.tsx:195-205`). Sigue sin probarse por
persona nueva; es FALTA_EVIDENCIA si alguien lo persigue, no un hueco del informe.

**FPS en 0 (H-15, MOLESTA): severidad razonable, causa inferida por el informe
refutable en código (ver R4).** El dato observado es sólido (panel y
`get_preview_metrics_wasm()` en 0.0 en todos los checkpoints;
`assisted.log:246-974`, incluido `rebuild_count: 2` preservado). No bloquea la
demo; MOLESTA es defendible. Pero la propuesta §5.6 pide "alimentar desde el
bucle real" algo que ya se alimenta cada ≥0,5 s de delta acumulado
(`preview_runtime.rs:2856-2873`): el defecto está en la escritura anidada bajo
lock (R4), así que el arreglo es menor que el "esfuerzo medio" estimado una vez
diagnosticado. Y el 0 también aparece en Edit (status bar "FPS 0" en la captura
`02-welcome-and-empty-editor.png`, verificada), no solo en Play como titula H-15.

**Infravalorados en el informe:**
- H-12 (Space sale de Play): MOLESTA es corto para ser el primer gesto de juego
  tras pulsar Play; el rodeo (clic en canvas) solo se conoce por el README de la
  demo. Sigue sin ser BLOQUEA porque el rodeo es de un clic.
- H-05 (reload descarta sin guardar): RODEA se sostiene, pero es pérdida
  silenciosa de datos; ningún `beforeunload` de escena existe (solo el de
  preferencias de dock, `frontend/src/hooks/useDockResize.ts:106-117`), pese a
  que la guarda TASK-138 intra-SPA sí existe para cambio de documento
  (`frontend/src/hooks/useEditorWorkspaceController.ts`, diálogos
  `UnsavedChangesDialog`). El informe lo clasifica bien; no lo infla.

**Inflados o mal encuadrados:** H-19 (toolbar) es un artefacto de automatización,
no un defecto visible para humanos (R5). H-20 está mal encuadrado (R3). H-13
mezcla un síntoma code-cierto (destino) con uno no sostenido en código (área de
acierto) (R6). La magnitud de tiempo de H-07 (~35–40 s/entidad) incluye esperas
Playwright: la dirección es real, la cifra no es tiempo humano (R11).

## Q5. ¿El top-3 del informe es el orden correcto?

No. El propio informe contiene la contradicción: su nota de orden dice que la
Prioridad 2 "es la de menor riesgo técnico posible" y que "sin esto, las
prioridades 1 y 3 ni siquiera se pueden probar en frío por una persona nueva",
pero la ordena segunda "porque sin juego no hay demo que abrir". Ese es un
argumento retórico, no de dependencia. Por dependencia falsable × esfuerzo:

1. **P2 (abrir/compartir) primero.** Bloquea la verificación en frío de
   *todo* lo demás (el playtest solo pudo abrir la demo por puente JS). Es la
   de menor esfuerzo con la infraestructura `sampleLoader` ya existente (Q2) y
   sin riesgo de diseño. Criterio: si P1 se arreglara primero, nadie podría
   comprobarlo en frío sin el puente.
2. **P1 (teclado) segundo, con alcance ampliado** a (d) gate/trigger y (e)
   semántica continua. Es el bloqueo de jugabilidad y desbloquea la prueba de
   P3. Debe absorber §5.1 (foco al entrar en Play): si no, su propio criterio
   de aceptación ("haz clic una sola vez en el canvas") institucionaliza el
   workaround de H-12 y P1 puede "pasar" dejando H-12 vivo (R13).
3. **P3 (detección posicional) tercero.** El informe acierta en que solo es
   comprobable tras P1. Además necesita spike de semántica (matching de
   `target_tag`: la receta dice `"player"` y la escena no tiene tags, solo
   nombres `Player/Coin/Goal` sin componentes de etiqueta — verificado en
   `scenes/DemoPlataformas.scene.json`), así que va detrás con experimento previo.

La propuesta §5.1 (foco) no merece top-3 propio: es un arreglo de minutos que
debe viajar dentro de P1. §5.6 (FPS) baja de esfuerzo con la causa real (R4)
pero su impacto (confianza en un panel) no supera a P1/P2/P3. Nada de §5
supera a P1–P3 una vez reclasificadas §5.10 (no-problema, R5), §5.14
(no-hallazgo, R7) y §5.15 (absorbida por P2, R3).

## Clasificación propuesta por propuesta

Claves: KEEP_AS_IS = no hacer nada / no es problema · CORREGIR = crear tarea con
el alcance mínimo indicado · EXPERIMENTO = spike previo necesario antes de
estimar · ACEPTAR_RIESGO = real pero se acepta · FALTA_EVIDENCIA = no crear
tarea aún; se indica la evidencia que falta.

| § | Propuesta del informe | Clasificación | Alcance mínimo / evidencia que falta |
|---|---|---|---|
| P1 | Teclado mueve y hace saltar en Play (H-01) | **CORREGIR** | Alcance ampliado: (a) brazo `impulse` o ruta velocidad en Play, (b) productor de teclado por borde/nivel, (c) grafo lateral en contenido/receta, **(d) gate/trigger** (Q1), **(e) semántica continua** (integrador+gravedad o nivel). Paso 0 tipo spike de diseño dentro de la tarea. Absorber §5.1. |
| P2 | Abrir/compartir sin puente: ruta GUI + Export JSON (H-03/H-04/H-20) | **CORREGIR** | Mínimo: extender patrón `sampleLoader`/`OPFS_FILES` a demo-plataformas + entrada visible (banner/paleta); NO selector de carpetas genérico en esta tarea. Export: File → Export Scene JSON desde el snapshot ya expuesto por puente. Incluir acción "abrir demo" del banner (§5.15) aquí. |
| P3 | Detección posicional moneda/meta (H-02) | **EXPERIMENTO** | Spike previo: definir matching de `target_tag` (la escena no tiene tags; la receta dice `"player"`), fuente de posiciones en Edit y Play, y escenario de solape provocado (teletransporte vía Inspector). Con la semántica decidida, pasa a CORREGIR tras P1. |
| 5.1 | Foco al canvas al dar a Play (H-12) | **CORREGIR** | Bajo: blur del botón o foco al contenedor del canvas en `handleTogglePlay` (`frontend/src/components/MenuBar.tsx:300-316`). Viaja dentro de P1. |
| 5.2 | "Open Logic" abre el grafo enlazado (+ zona de clic) (H-13) | **CORREGIR** | Solo el destino: `handleOpenBoundLogic` ignora el id (`useSceneHandlers.ts:805-810`); cablear el asset enlazado. La sub-afirmación de zona de acierto no se sostiene en código (R6): no incluir sin reproducción humana. |
| 5.3 | Primer frame del clip en Edit (H-14) | **CORREGIR** | `restore_authored_sprite` pone `rect=None` (`preview_runtime.rs:987-992`): aplicar el rect del primer frame del clip enlazado en no-Play. |
| 5.4 | Aviso ante reload con cambios sin guardar (H-05) | **CORREGIR** | Bajo-medio: `beforeunload` cableando el dirty TASK-138 existente (`useLogState`); hoy solo hay `beforeunload` de preferencias de dock. |
| 5.5 | Cheat Sheet sin prometer WASD + teclas en escena (H-17) | **CORREGIR** | Bajo: el grupo PLAY es texto hardcodeado ficticio (`useAppCommandPalette.tsx:351-359`); "gamepad" no tiene implementación en todo el repo. Retirar/reformular ya; tras P1, alinear con lo real. |
| 5.6 | FPS/frame-time reales (H-15) | **CORREGIR** | Bajo-medio real: reestructurar `emit_events` para no llamar `get/set_metrics` dentro del lock de sesión (R4). No hace falta "alimentar desde el bucle": ya se alimenta. |
| 5.7 | Commit con Enter en campos numéricos (H-18) | **CORREGIR** | Bajo: añadir Enter→commit/blur en `Vec2Editor` y hermanos (`ComponentEditor.tsx:172-195`); el editor multi-entidad ya lo hace (`InspectorPanel.tsx:328-349`). |
| 5.8 | Entidad visible al crear: preset o "sin componentes" (H-16/H-07) | **CORREGIR** | Mínimo primero: marca visible "sin componentes" en la fila (bajo). El preset Transform+Sprite es mejora posterior medible contra el coste actual. |
| 5.9 | Importación por lotes (H-09) | **CORREGIR** | Medio: `multiple` en los inputs (`ProjectAssetBrowser.tsx:578-587`, `AssetNavigator.tsx:395-403`) + un solo resumen final en vez de un `ConfirmDialog` por imagen (`ProjectAssetBrowser.tsx:904-917`). |
| 5.10 | Toolbar visible o retirada (H-19) | **KEEP_AS_IS** | No es problema de producto: anclas legacy deliberadas para tests Playwright, `pointer-events:none` (`frontend/src/styles.css:4181-4219`). Eliminarlas rompería esos tests; ningún humano las percibe. |
| 5.11 | Drag de entidades en Edit (H-08) | **CORREGIR** | El previo "probar si ya existe" queda resuelto por código: no existe picking (sin `Pointer`/`MouseButton`/plugin de picking en `crates/editor-bevy` ni `editor-wasm`; el viewport solo hace pan/zoom, `useCanvasViewport.ts:98-117`). Tarea de implementación con smoke test de 2 min al inicio. |
| 5.12 | Renombrar "+ From Recipe" (H-11) | **CORREGIR** | Bajo: etiqueta visible sin depender del `title` (`HierarchyPanel.tsx:1045-1051`). |
| 5.13 | `actuator.translate`: campos X/Y + productor Vec2 (H-06) | **EXPERIMENTO** | Spike previo doble: (1) gesto humano de conexión en React Flow sin probar por humano (código sí implementa, Q4); (2) semántica del Vec2: `translate` fija posición absoluta desde el puerto de entrada (`logic_evaluator.rs:842-854`) y ningún sensor produce Vec2 — campos X/Y solos no crean un movimiento construible. Decidir productor o retirar el nodo del catálogo visible. |
| 5.14 | Probar "Import image…" en modo Scene (H-10) | **KEEP_AS_IS** | Cerrado como no-hallazgo por código (R7). Smoke runtime opcional de 2 min; no crear tarea de arreglo. |
| 5.15 | Respetar `?skip-welcome=1` + orientar primera pantalla (H-20) | **CORREGIR** | Premisa refutada (R3): el parámetro sí se respeta para el overlay; el banner es diseño S5. Alcance mínimo redefinido y fusionado en P2: añadir acción "abrir demo/ejemplo" al banner. No pedir que el parámetro oculte el banner. |
| 5.16 | Contador Scenes coherente (H-21) | **FALTA_EVIDENCIA** | Una sola observación sin captura dedicada. El contador es el registro de escenas (`useScenes.ts:22-29`, poll `list_scenes_extended`), no el documento en memoria: puede ser definición correcta y UX confusa a la vez. Falta: reproducción controlada (cargar sin guardar → panel) y decisión de definición antes de estimar. |

Ninguna propuesta queda en ACEPTAR_RIESGO: los problemas reales tienen arreglo
acotado o experimento barato; los que no, resultaron no-problemas en código
(5.10, 5.14) o quedan sin evidencia suficiente (5.16). Si hubiera que dejar una
en riesgo aceptado por prioridad, sería 5.16 tras reproducirla.

## Afirmaciones del informe que refuto o matizo

**R1 — "Las tres causas hay que arreglar" (H-01/P1): incompleto.** Faltan (d) el
desajuste gate/trigger con submit incondicional de impulso y (e) la semántica de
movimiento continuo. Detalle y líneas en Q1. Un arreglo literal de (a)+(b)+(c)
puede dejar el salto muerto (si se comprueba el trigger) o disparándolo al
spawnear (si no se comprueba), y no puede cumplir el criterio "subir y caer" ni
"centroide creciente fotograma a fotograma" sin (e).

**R2 — "No hay ruta visible por GUI para abrir la demo del repo" (H-03, título):
sobre-generalizado.** Sí hay ruta GUI para abrir un ejemplo del repo
(`platformer-minimal` vía Welcome Tour → `TutorialStepper.tsx:131-143` →
`sampleLoader.ts:99-131`). Es cierta solo con el sujeto restringido a
`demo-plataformas`. Ninguna de las dos sesiones abrió el Welcome Tour
(PLAYTEST.md "Pendiente"; informe §6.7), así que el hueco es de cobertura de
ambos pases, no solo del playtest.

**R3 — "`?skip-welcome=1` no oculta el banner" / parámetro no obedecido (H-20):
refutado tal cual.** El parámetro oculta el `WelcomeOverlay`
(`frontend/src/components/WelcomeOverlay.tsx:185-190` y guarda de retorno en
`:237-238`). La superficie de la captura `02-welcome-and-empty-editor.png`
(verificada visualmente: tira oscura con "Create blank scene / Open Logic
Editor / Dismiss") es el `OnboardingBanner`
(`frontend/src/components/OnboardingBanner.tsx:84-127`), que no lee el
parámetro porque su diseño S5 es de exclusión mutua: cuando el overlay se
omite, el banner se muestra a propósito (comentario en
`WelcomeOverlay.tsx:246-248`). Lo válido de H-20 es solo el residuo: el banner
no ofrece abrir ejemplos. La aceptación de §5.15 ("con el parámetro no hay
banner") pide romper ese diseño; debe reformularse como en la tabla.

**R4 — Causa inferida de H-15 ("las métricas no se alimentan desde el bucle
real"): refutada en su mecanismo (INFERIDO-en-código, consistente con lo
observado).** `emit_events` sí calcula fps/frame-time cada ≥0,5 s de delta
acumulado y llama a `set_metrics` en ambos modos (schedule `Last`, sin
`run_if`: `preview_runtime.rs:1802`, `:2856-2873`). El fallo está en la
anidación: todo ocurre dentro de un cierre `with_session_mut`
(`preview_runtime.rs:2845-2878`), y `get_metrics`/`set_metrics` vuelven a llamar
a `with_session_mut` (`crates/editor-bevy/src/preview_inspector.rs:227-233`,
`:116-125`), que usa `try_lock` con spin y devuelve `None` si no puede tomar el
lock ya tomado en el mismo hilo (`crates/editor-model/src/ports.rs:193-201`). Resultado:
la escritura cae al fallback thread-local y `get_preview_metrics_wasm` lee
primero la sesión (default 0,
`crates/editor-bevy/src/wasm_preview.rs:12-16`). Esto predice exactamente el
log: `fps:0.0` pero `rebuild_count:2` preservado (la ruta de warnings sí escribe
sin anidar, `preview_inspector.rs:160-176`). El informe acierta el síntoma y
erra la causa; §5.6 debe pedir reestructurar el lock, no "alimentar el bucle".
Limitación honesta: es deducción de código sin re-ejecución en esta revisión;
es falsable con un test que instale sesión y compruebe `get_metrics` tras un
flush de `emit_events`.

**R5 — H-19 (toolbar en −10000 px) como defecto de layout: causa refutada.**
Es deliberado: `.menubar-legacy-actions` se coloca fuera de pantalla a propósito
para tests Playwright legacy, con `pointer-events:none` salvo el ancla `load-btn`
en sus coordenadas offset (`frontend/src/styles.css:4181-4219`, comentarios
explícitos). Para una persona no hay affordance falsa que descubrir: los botones
simplemente no están en la interfaz. El "primer clic" del playtest sobre el
Load invisible es comportamiento de una sonda guiada por DOM, no de un usuario.
§5.10, KEEP_AS_IS.

**R6 — H-13 síntoma A ("el área de acierto invade el resto de la fila"):
no sostenido en código; síntoma B confirmado con causa exacta.** La insignia es
un `<button>` propio con `stopPropagation`
(`frontend/src/components/HierarchyPanel.tsx:1274-1286`): su área de acierto es
su caja. El mis-click del constructor es compatible con apuntar al centro-derecha
de la fila donde la insignia vive, no con una invasión de área. En cambio el
destino es code-cierto: `handleOpenBoundLogic` recibe `_entityId` y solo hace
`requestMode("logic")` (`frontend/src/hooks/useSceneHandlers.ts:805-810`), así
que nunca abre el grafo enlazado. Separar ambos: B es CORREGIR; A necesita
reproducción humana antes de entrar en la tarea.

**R7 — F-03/H-10 (importar exige cambio de modo): refutado por código.** El
panel ASSETS en modo Scene tiene un "Import image…" real y funcional: escribe el
PNG en `resources/` con estado inline, sin modal y sin cambio de modo
(`frontend/src/components/AssetNavigator.tsx:351-403`, TASK-65). Visible en la
captura 02 verificada. El constructor llegó por la ruta de Project
Browser/asset-authoring (contaminada por TASK-41, declarado) e infirió la
necesidad. El informe lo deja correctamente PENDIENTE; esta revisión lo cierra
como no-hallazgo de producto. Queda una fricción menor distinta no registrada:
hay dos superficies de import con contratos distintos (una con modal por imagen
y otra inline sin modal).

**R8 — H-18 causa "inferida, nadie leyó el handler" (§6.8): resuelta.** El
editor de un solo entity comitea Vec2 solo en `onBlur`, sin handler de Enter
(solo Escape): `frontend/src/components/ComponentEditor.tsx:172-195`. El editor
multi-entidad sí hace Enter→blur (`frontend/src/components/InspectorPanel.tsx:328-354`).
La inconsistencia entre ambos editores es el defecto; el arreglo es replicar el
patrón existente. §5.7 baja a esfuerzo bajo.

**R9 — §6.3 "drag de entidades en Edit: pendiente de probar": resuelto hacia
"no existe" por código.** Sin picking en Rust (cero hits de
`Pointer`/`MouseButton`/picking en `crates/editor-bevy` y `editor-wasm`) y con un
hook de viewport que solo implementa pan (Space/botón central) y zoom
(`frontend/src/hooks/useCanvasViewport.ts:98-117`). §5.11 pasa de experimento
de descubrimiento a CORREGIR con smoke inicial.

**R10 — H-01 en Edit de pasada: matiz de alcance.** El informe centra (a)/(b) en
Play; en Edit el teclado también está muerto porque `update_keyboard_state`
solo corre en Play (`preview_runtime.rs:1751`). Si el arreglo de P1 pretende
preview en Edit con teclas (coherente con `apply_actuator_outputs_in_preview`,
`preview_runtime.rs:2985-3074`), hay que incluirlo explícitamente o declararlo
fuera de alcance.

**R11 — Magnitud de H-07 (~35–40 s/entidad, ~200 interacciones): dirección
válida, cifra no humana.** Las medidas son de Playwright con esperas de UI
declaradas; una persona teclea más rápido y sin polls. El falsable del
constructor (preset + arrastre reducen interacciones) sigue siendo la métrica
buena; la extrapolación "multiplica en niveles reales" es plausible pero no
medida en humano. No cambia la clasificación de §5.8.

**R12 — §2.1 "Importar vía Project Browser es la ruta que mejor funcionó":
matiz.** Es la ruta que mejor funcionó *en las dos sesiones que la usaron*. La
otra superficie (AssetNavigator) no fue ejercitada como importador por ninguna
(R7). "Mejor" no está establecido comparativamente.

**R13 — Inconsistencia interna del criterio de P1:** la comprobación falsable
exige "haga clic una sola vez en el canvas" antes de mantener la flecha, es
decir, hornea el workaround de H-12 como condición de éxito. Con §5.1 sin
hacer, P1 puede darse por bueno dejando H-12 vivo. Al fusionar §5.1 en P1 el
criterio debe exigir éxito sin clic previo.

**R14 — H-02 "proximity constante": precisión.** Ver Q3: constante por
configuración; con `distance` editable puede disparar siempre. La afirmación
de la receta concreta (2.0 < 2.0) es exacta.

## Hallazgos importantes ausentes en las fuentes

**A1. (d) Gate/trigger + submit incondicional** — desarrollado en Q1/R1. Es el
hallazgo ausente más serio: cambia el alcance de P1 y explica por qué un arreglo
aparentemente mínimo de (a)+(b) puede no mover nada o mover solo.

**A2. Causa real del FPS 0 (lock anidado)** — R4. Ausente en ambas fuentes
(dejaron la causa como inferida genérica). Incluye un olor de rendimiento
derivado: cada flush de métricas dentro del lock hace spin de hasta 10 000
intentos `try_lock` por llamada anidada (`ports.rs:193-201`) antes de rendirse.
INFERIDO-en-código; cuantificarlo exige medición runtime fuera de esta revisión.

**A3. Ruta GUI de ejemplo por Welcome Tour** — R2/Q2. Ausente en ambas fuentes
porque nadie abrió el tour; es la reutilización exacta que P2 necesita.

**A4. `SensorStateCache` huérfano** — inicializado y nunca usado para emitir en
producción (Q1b). Evidencia de diseño a medias que el arreglo de (b) debería
recuperar o retirar, no ignorar.

**A5. Doble superficie de import con contratos distintos** — Project Browser
(modal por imagen) vs AssetNavigator (inline, sin modal, en Scene). Ninguna
fuente comparó ambas; H-09/H-10 quedan cojos sin esta foto. Afecta al alcance de
§5.9: el patrón sin-modal ya existe en casa.

**A6. `gamepad` con cero implementación** — la etiqueta del Cheat Sheet no
describe una capacidad del editor que la demo no honre: no hay polling de
gamepad en Rust ni en frontend (búsqueda sin hits fuera de la propia etiqueta,
`useAppCommandPalette.tsx:356`). H-17 es más grave que "ayuda que promete WASD":
anuncia un dispositivo inexistente. §5.5 debe retirar la entrada, no esperar a P1.

**A7. Teclado muerto también en Edit** — R10. Menor, pero acota P1.

**A8. Tags inexistentes para `target_tag`** — la escena no define ningún tag y
la receta usa `"player"` en minúscula frente a la entidad `Player`; cualquier
matching futuro necesita fuente de verdad nueva. Ausente en H-02/P3, que dan por
hecho que "detectar por posición" es solo geometría.

## Top-3 propio (difiere del informe)

1. **P2 — Abrir/compartir la demo sin puente** (CORREGIR, alcance mínimo vía
   `sampleLoader`). Primero por dependencia: sin esto, P1 y P3 no son
   verificables en frío, que es exactamente como se midió el problema.
2. **P1 — Teclado en Play** (CORREGIR con alcance ampliado (a)–(e), absorbiendo
   §5.1). Segundo porque desbloquea la prueba de P3 y es el bloqueo de
   jugabilidad; su paso 0 (semántica continua) es el único riesgo de diseño real.
3. **P3 — Detección posicional** (EXPERIMENTO previo de matching, luego
   CORREGIR). Tercero por dependencia de P1 y por la indefinición de
   `target_tag` (A8).

Lo que el informe acierta y no toco: el síntoma H-01 doblemente medido, la
persistencia real (guardar/recargar verificado por snapshot y OPFS en ambas
sesiones), los clips como única primitiva visible en Play, y el tono honesto de
§6 al no afirmar lo no probado. Mis refutaciones son de completitud causal,
encuadre de tres menores y orden de prioridades — no de las observaciones base,
que sobreviven a la revisión.

— Fin de la revisión goldfish. Solo lectura; ningún fichero del repo modificado.
