# SPIKE TASK-149 — Decisión de semántica de matching para sensores posicionales

Fecha: 2026-12-16. Rol: investigador spike (solo decisión; sin cambios de
producción). Ficha: `backlog/tasks/task-149 - SPIKE-semantica-de-matching-para-sensores-posicionales-collision-proximity-target_tag.md`.
Origen: P3 (EXPERIMENTO) de la revisión goldfish
(`examples/demo-plataformas/feedback/goldfish-review.md`, Q3 y tabla P3),
hallazgo F-09/H-02 de la demo de plataformas.

## 1. Decisión en una tabla

| Sensor | Valor emitido (contrato) | Matching de `target_tag` | Disparo observable |
|---|---|---|---|
| `sensor.collision` | `Float(1.0)` si la AABB del dueño solapa (bordes inclusivos) la AABB de cualquier objetivo emparejado; si no, `Float(0.0)` | Nombre efectivo de entidad, case-insensitive ASCII con trim; dueño excluido; tag vacío/ausente no empareja nunca | Flanco de entrada 0→1: `SensorEvent` → binding `dirty` + entrada en el ring de activaciones, mismo frame |
| `sensor.proximity` | `Float(gap)`: distancia mínima borde-a-borde entre AABBs (0.0 tocando/solapando); sin objetivo emparejado, `Float(f32::MAX)` | Ídem | Flanco 0→1 de `gap < threshold` del `controller.compare` aguas abajo (o de «hay objetivo» si no hay compare); mismo frame |

Geometría compartida: AABB desde tamaño efectivo del sprite
(`custom_size` → rect del clip → tamaño de imagen → fallback 100×100),
escala del `Transform2D`, desplazamiento por `Anchor`, y expansión
conservadora por rotación. Con esta definición,
`collision == 1.0` ⟺ `proximity == 0.0` para el mismo par dueño/objetivo.

## 2. Método y evidencia abierta

Se leyó la ficha y el código en su sitio (no solo búsqueda):
`logic_evaluator.rs` (registro, evaluadores, submit a bus, tests T18/T19),
`logic_dispatch.rs`, `sensor_event.rs`, `sensor_state_cache.rs`,
`actuator_bus.rs`, `keyboard_state.rs`, `bevy_logic_binding.rs`,
`logic_recipes.rs`, `preview_runtime.rs` (spawn, schedules, drenaje en
Edit, productor de marcadores), recetas builtin y espejo de la demo,
escena `DemoPlataformas.scene.json`, modelo
(`document.rs`, `component.rs`, `logic_registry.rs`, `user_schemas.rs`),
`frontend/src/components/logicNodeFields.ts` y panel del ring de
activaciones. Se ejecutaron los tests T18/T19 actuales
(`bld rust cargo test -p editor-bevy --lib -- test_collision_evaluator_no_collision test_proximity_evaluator_default_distance`):
2 passed. El prototipo ejecutable quedó en `/tmp/ux-fix-149/poc_sensors.py`
(fuera del repo, por whitelist) y pasó 17/17 chequeos contra la escena real.

## 3. Estado actual (verificado en código)

1. **Stub literal, sin rama por modo.**
   `CollisionEvaluator::evaluate` ignora nodo e inputs y devuelve
   `vec![PortValue::Float(0.0)]`
   (`crates/editor-bevy/src/logic_evaluator.rs:932-939`, retorno en :937).
   `ProximityEvaluator::evaluate` devuelve
   `field_values["distance"]` o 999 (`:1000-1010`, lectura en :1003-1008) y
   nunca lee `target_tag`. La hipótesis de la ficha («siempre 0»,
   «constante 2.0 < 2.0») es **cierta literalmente**. Los comentarios de
   registro (`:628-631`, `:695-698`) aún afirman que leen `target_tag`:
   documentación obsoleta.
2. **Tests que fijan el stub.** T18
   (`logic_evaluator.rs:2485-2500`) pasa con `target_tag:"hazard"` presente
   y aun así espera 0.0; T19 (`:2502-2517`) espera el 2.0 del campo. Ambos
   verdes hoy (ejecutados en este spike).
3. **El estado se borró sin productor.** Los thread-locals
   `COLLISION_STATE`/`PROXIMITY_STATE` se eliminaron en OE-NEW-05
   (`:1109-1115`, commit `1b81257`) porque ningún sistema los poblaba; la
   propia nota prescribe reintroducirlos «vía un sistema Bevy real
   `update_collision_state`/`update_proximity_state`, no un stub
   thread-local».
4. **Los evaluadores no tienen contexto.** El trait es
   `evaluate(&self, node, inputs)` sin entidad ni mundo
   (`crates/editor-model/src/logic_registry.rs:81-85`). En
   `evaluate_nodes_in_order` (`logic_evaluator.rs:237-278`) el
   `entity_bits` solo llega al submit de actuadores (`:272-273`), nunca al
   evaluador (`:266`). Los sensores que sí funcionan leen estado global
   sin dueño: teclado (`KeyPressedEvaluator`, `:875-876`, lee el fallback
   dual-write de `crates/editor-bevy/src/keyboard_state.rs:75-98`) y
   marcadores de animación (`:1032-1047` + thread-local `:1068-1078`,
   cuyo residual de cross-talk entre entidades está documentado en
   `:1074-1076`). Para sensores posicionales el cross-talk no es un
   detalle: dos dueños con la misma receta necesitan valores distintos.
5. **Despacho edge-triggered e idle-skip.** Solo se evalúa un binding
   `dirty` con `binding_version > 0`
   (`crates/editor-bevy/src/logic_dispatch.rs:88-110`, filtro en :92); el
   observer `mark_bindings_dirty` (`:44-81`) pone `dirty`, bump version y
   empuja al ring (`:67-76`) al recibir `SensorEvent`
   (`crates/editor-bevy/src/sensor_event.rs:17-26`). El único productor
   real de `SensorEvent` en producción es el cruce de marcadores
   (`crates/editor-bevy/src/preview_runtime.rs:1581-1593`, trigger en
   :1585). `SensorStateCache` (`sensor_state_cache.rs:19-63`) existe como
   recurso (`preview_runtime.rs:1697-1698`) pero ningún sistema lo
   consulta para emitir, y `remove_entity` (`sensor_state_cache.rs:54-56`)
   no tiene llamadores en producción: si se cablea el productor sin poda,
   la caché fuga entradas al respawn.
6. **Los terminales de las recetas builtin no hacen nada visible.**
   `actuator.emit_signal` sí comprueba el trigger (`logic_evaluator.rs:390-400`)
   y envía el campo `player_nearby`, pero `apply_single_output`
   (`crates/editor-bevy/src/actuator_bus.rs:92-181`) solo tiene ramas
   translation/rotation/scale/color/animation y cae en `_ => {}`
   (`:178-179`): sin consumidor en Play. En Edit, el drenaje
   (`preview_runtime.rs:3040-3089`) solo atiende `animation` y
   Vec2/Float→`Velocity`; una `Action` se ignora. Peor:
   `actuator.modify_health` somete `health_delta` **sin comprobar el
   trigger** (`logic_evaluator.rs:375-383`, a diferencia de emit_signal y
   set_animation `:408-411`), y tampoco tiene rama consumidora en Play.
   Conclusión: arreglar los sensores no basta para dar efecto visible a
   `proximity_trigger`/`health_damage`; hacen falta tareas derivadas (§7).
7. **No hay tags.** El modelo de entidad es `name` + `components[]`
   (`crates/editor-model/src/document.rs:117-133`,
   `crates/editor-model/src/component.rs:7-13`). Los únicos componentes
   builtin son 6: Name, Transform2D, Sprite2D, Visible, Locked,
   LogicBinding (`crates/editor-application/src/registry/user_schemas.rs:42-43`,
   semillas :51-193). La escena demo tiene nombres `Player/Ground/Platform/Coin/Goal`
   sin ningún tag; la receta dice `"player"` en minúscula frente a `Player`.
8. **La GUI ni siquiera puede escribir `target_tag`.**
   `sensor.collision` no declara campos editables y `sensor.proximity`
   solo expone `distance` (`frontend/src/components/logicNodeFields.ts:15-20`
   y `:69-71`): hoy el campo de la receta solo existe en JSON a mano.
9. **El nombre Bevy no se spawnea desde `Entity.name`.**
   `spawn_entity` solo inserta `Name` Bevy si existe componente
   `editor.Name` (`preview_runtime.rs:2414-2419`, `BevyName::new` en :2417),
   que la GUI nunca crea (0 referencias en `frontend/src`). Los hijos de
   instancia salen igual (`spawn_preview_entity`, :2611-2614;
   `PreviewEntity` ni siquiera lleva campo nombre,
   `crates/editor-bevy/src/instance_projection.rs:12-19`). Un productor
   que pregunte por `Name` en el mundo Bevy no encuentra a `Player`.

## 4. Decisión

### 4.1 Matching de `target_tag`: nombre efectivo de entidad

- **Fuente única:** el nombre efectivo en el mundo Bevy = valor de
  `editor.Name` si la entidad lo tiene; en caso contrario, `Entity.name`
  de la escena, insertado como `Name` Bevy en el spawn (tarea derivada D1:
  fallback en `spawn_entity`/`spawn_preview_entity`). Motivo: `Entity.name`
  es la identidad visible y renombrable en jerarquía/inspector (Renombra vía
  `RenameEntity`, `frontend/src/hooks/useSceneHandlers.ts:685-687`), y hoy
  es la única fuente que la demo ya tiene poblada.
- **Normalización:** comparación ASCII case-insensitive tras trim de
  espacios (`"player"` = `"Player"` = `" PLAYER "`). Falsable en el PoC (S5).
- **Auto-exclusión:** el dueño nunca se empareja consigo mismo, aunque
  comparta nombre con su tag. Sin esto, un sensor sobre `Player` con tag
  `player` dispararía siempre.
- **Fail-closed:** tag vacío, ausente o sin entidades emparejadas ⇒
  collision 0.0 y proximity `f32::MAX`. Nunca «cualquier entidad».
- **Múltiple:** emparejan todas las entidades con ese nombre efectivo
  (dos `Coin` emparejan `coin`, PoC S4); collision = «alguna solapa»,
  proximity = mínimo gap.
- **Residual aceptado:** los hijos de instancia sin `editor.Name` no
  emparejan por nombre en v1 (su proyección no transporta `Entity.name`).
  Documentado; si importa, es extensión de `PreviewEntity`, no de este spike.

### 4.2 Geometría: AABB compartida por ambos sensores

No hay colider en el modelo: lo único disponible por entidad es
`Transform2D` (translation/rotation/scale, esquema en
`user_schemas.rs:69-99`) y `Sprite2D` (asset/color/anchor,
`user_schemas.rs:101-131`; sin campo `custom_size` en esquema). El spawn
materializa `Transform`/`Sprite` Bevy (`preview_runtime.rs:2421-2482`,
inserciones en :2520-2522). Tamaño efectivo, misma precedencia
que el render Bevy:

1. `Sprite.custom_size` si Some (quads/fallback 100×100:
   `preview_runtime.rs:562,586`);
2. rect del frame si hay clip reproduciendo (en Edit el rect es None al
   restaurar el sprite, y manda el tamaño de imagen);
3. tamaño de la imagen resuelta;
4. sin sprite ⇒ punto 0×0 en la translation (collision = punto dentro de
   la AABB ajena; caso degenerado documentado).

Caja: centro desplazado por Anchor,
`centro = translation + (0.5 − anchor) · (tamaño · escala)` por eje, y
semiextensiones expandidas por rotación:
`hx' = |cosθ|·hx + |sinθ|·hy` (índem `hy'`), conservadora (posibles
falsos positivos en esquinas rotadas; falsable y aceptado en v1).
Se lee `Transform` local: el spawn actual no inserta padre (`ChildOf`)
en ninguna de las dos rutas, así que local == global hoy; si mañana se
parenta, el productor debe pasar a `GlobalTransform`.

Para la demo los tamaños coinciden en Edit y Play (frame == imagen:
Player 48×48, Goal 48×64, Coin 32×32; Ground 64×32×escala 14 = 896×32):
el PoC midió los PNG reales y las `animation_clips` de la escena
(`DemoPlataformas.scene.json:217-278`).

### 4.3 `sensor.collision` — contrato exacto

`Float(1.0)` ⟺ existe objetivo emparejado cuya AABB solapa la del dueño
con bordes inclusivos (tocar = colisión); en cualquier otro caso
`Float(0.0)`. Sin snapshot del productor (tests headless, entrada JS
wasm): 0.0 inerte, como hoy. Cadena con la receta existente sin cambios:
`controller.compare greater_than 0.0` (`recipes/health_damage.json:21-22`)
dispara exactamente en solape. Falsable: AABBs que comparten un borde ⇒ 1.0
(PoC S3, caso centros a 30px con solape ⇒ 1.0 aunque la distancia entre
centros sea 30).

### 4.4 `sensor.proximity` — contrato exacto

`Float(gap)` con gap borde-a-borde: 0.0 si se tocan/solapan; si hay hueco
en ambos ejes, hipotenusa de los huecos x/y. Sin objetivo: `f32::MAX`
(finito serializable; el viejo 999 fallaría en escenas que ya superan
999px de span — la propia demo separa Player y Goal en 580px de centros).
El campo `distance` del nodo queda **obsoleto**: el evaluador lo ignora;
el umbral vive solo en el `controller.compare` aguas abajo
(`CompareEvaluator`, `logic_evaluator.rs:945-977`; `less_than` estricto en
:966, por eso gap == threshold no dispara: PoC S3 gap=2.0 ⇒ false).
Consecuencia de compatibilidad feliz: el threshold 2.0 de la receta
builtin pasa a significar «a 2px o menos de tocar» y **no hace falta
tocar la receta** para que la meta funcione al alcanzarla; bajo
distancia entre centros ese mismo 2.0 exigiría solape exacto de centros
(centros demo a 580.04px, PoC S1) y la receta habría que reescribirla.
Grafos de usuario con campo `distance`: la clave queda ignorada sin error
(la validación de grafos es estructural — nodos/puertos/controladores/ciclos,
`validate_logic_graph` en `crates/editor-model/src/logic_validation.rs:75` —
sin validación de claves de `field_values`).

### 4.5 Productor, despacho y coste por frame

Nuevo sistema `update_positional_sensors` (editor-bevy), registrado:

- **Play:** antes de `dispatch_dirty_bindings`
  (mismo patrón que `update_keyboard_state`, `preview_runtime.rs:1748-1753`).
- **Edit:** antes de `apply_actuator_outputs_in_preview` y después de
  `rebuild_preview_world` (vecino de `preview_runtime.rs:1795-1801`),
  para que el teletransporte vía Inspector se verifique sin Play
  (escenario del spike goldfish P3).

Cada frame: (1) construir la lista de entidades candidatas
`(Entity, Transform, Option<Sprite>, Option<Name>)`; (2) por cada binding y
cada nodo sensor posicional de su grafo, calcular el valor con §4.1-4.4 y
guardarlo en un `Resource` snapshot claveado por `(entity_bits, node_id)`
(reconstruido por frame ⇒ sin fuga al respawn); (3) decidir «activo» —
collision: valor > 0.5; proximity: aplicar el compare aguas abajo
(siguiendo el edge desde el puerto `distance` hasta el
`controller.compare` y su `threshold`/`operator`, misma semántica que
`logic_evaluator.rs:965-970`; sin compare aguas abajo, activo = «hay
objetivo») — y en flanco 0→1 disparar
`SensorEvent{entity_bits, node_id, payload: Float(valor)}` vía `Commands`
(el observer marca dirty y empuja al ring en el mismo frame;
`logic_dispatch.rs:44-81`). En flanco 1→0 solo se actualiza
`SensorStateCache` (R2: sin evento, `sensor_state_cache.rs:49-51`).
El productor poda `SensorStateCache` a las entidades vivas cada frame
(arregla la fuga de `remove_entity` sin llamadores, §3.5).

El evaluador pasa a ser un lector fino del snapshot. Como el trait no
recibe contexto (§3.4), se añade método con default en `NodeEvaluator`
(«con contexto de sensor»: entidad dueña + valor ya calculado) que por
defecto delega en `evaluate`; collision/proximity lo sobrescriben y, sin
contexto/snapshot, devuelven los inertes 0.0/`f32::MAX`. La geometría
queda en el productor (único con acceso a queries), no en el evaluador.
`evaluate_logic_binding` gana el snapshot como parámetro opcional que
hilvanan `dispatch_dirty_bindings` y `apply_actuator_outputs_in_preview`
(ambos son sistemas con acceso a `Res`); la entrada JS wasm queda inerte
sin snapshot (residual documentado, igual que hoy).

**Coste:** O(bindings × sensores × objetivos) tests AABB por frame, con
salida anticipada en collision (primer solape) y mínimo en proximity.
Demo: 1 binding × 1 sensor × 4 candidatos. Presupuesto falsable para la
tarea de implementación: escena sintética de 500 entidades con 50
bindings < 1 ms de mediana por frame; sin partición espacial en v1.
El descubrimiento del threshold se cachea por
`(asset_id, node_id, binding_version)` en el propio productor para no
clonar el asset del registro por frame (`get_logic_graph_asset` clona). Los
bindings no-dirty no se evalúan (idle-skip intacto, R5 en
`logic_dispatch.rs:17-20`): un sensor activo y quieto no reevalúa; moverse
sin cruzar el umbral tampoco (el valor fresco ya está en el snapshot si
otro sensor ensucia el binding).

**Observabilidad:** el flanco de entrada produce entrada en el ring con
`node_id` del sensor (visible en `RuntimeCausalityPanel`,
`frontend/src/components/RuntimeCausalityPanel.tsx:167-172`). Ese es el
camino de verificación en Edit y Play de la demo; el efecto del terminal
`emit_signal` sigue siendo nulo hasta la tarea D4 (§7).

### 4.6 Compatibilidad

- **Recetas builtin** (`crates/editor-bevy/recipes/`, sembradas en
  `crates/editor-bevy/src/logic_recipes.rs:93-97`): `health_damage` no
  cambia (tag `hazard`, compare > 0.0 ya es el contrato de §4.3).
  `proximity_trigger` conserva threshold 2.0 (ahora «2px de gap»);
  solo debe perder el campo `distance` y corregir su descripción
  «enters radius» (`logic_recipes.rs:113`) por «within gap of target».
  El espejo de la demo (`examples/demo-plataformas/logic-graphs/proximity_trigger.json`)
  debe sincronizarse igual. `platformer_jump` no se toca.
- **Escena demo:** sin cambios. `"player"` empareja `Player` por §4.1;
  `Goal` ya lleva el binding (`DemoPlataformas.scene.json:208-213`).
  `Coin` no lleva `LogicBinding` (componentes en :132-168): un
  coleccionable por collision es contenido nuevo (D7), no requisito del sensor.
- **Grafos de usuario:** valores antes constantes pasan a reales por
  flancos; un grafo que abusara del stub (p. ej. `distance:1.0 < threshold:2.0`
  para forzar siempre) cambiará de comportamiento. No hay migración
  recuperable (el stub no codificaba intención); se anota para release notes.
- **GUI:** `target_tag` pasa a campo texto editable en ambos sensores y
  `distance` sale de `sensor.proximity` en
  `frontend/src/components/logicNodeFields.ts` (D2).
- **Tests:** T19 debe esperar `f32::MAX` sin snapshot (T18 sigue 0.0);
  la geometría pura se testea sin mundo Bevy (D5).

## 5. Alternativas comparadas y descartes

| Dimensión | Elegida | Descartada | Motivo falsable |
|---|---|---|---|
| Fuente de matching | Nombre efectivo (editor.Name → Entity.name), case-insensitive | Nuevo `editor.Tags` | Correcto a largo plazo, pero exige esquema+GUI+spawn+migración para desbloquear la demo; queda como fase 2 opcional (D6). Hoy la demo ya tiene nombres |
| Fuente de matching | Ídem | Solo Bevy Name / `editor.Name` | La GUI nunca crea `editor.Name` (0 hits en frontend) y la demo no lo tiene: `Player` no emparejaría (§3.9) |
| Fuente de matching | Ídem | StableId de entidad | Preciso pero opaco: una receta diría `target_tag:"ent_1797…"`, ilegible e intransferible entre escenas |
| Geometría proximity | Gap borde-a-borde entre AABBs | Distancia entre centros | Con threshold 2.0 vigente solo dispararía en solape exacto de centros (PoC S1: 580.04px; S3: centros a 30px solapando no dispararía). collision ≠ (proximity==0) |
| Geometría proximity | Ídem | Círculos por diagonal | Falsos positivos en esquinas equivalentes a la expansión rotada, sin mejor lectura de «distancia» |
| Estado al evaluador | Resource snapshot + método trait con default | Thread-local con «dueño actual» | Diff mínimo al estilo teclado/marcadores, pero: la nota OE-NEW-05 lo desaconseja (`logic_evaluator.rs:1114-1115`); valores stale si el productor no corrió; el cross-talk documentado en marcadores (`:1074-1076`) aquí corrompería valores, no solo eventos. Test «dos dueños, misma receta, distancias distintas» lo falsaría en versión node_id-only |
| Reevaluación | Flancos vía SensorStateCache (R2/R3) | Polling: bindings posicionales siempre dirty | Rompe idle-skip R5 (`logic_dispatch.rs:17-20`) y el diseño edge-only (`:12-15`); reevalúa cada frame sin cambio observable |

## 6. Prototipo (AC2)

`/tmp/ux-fix-149/poc_sensors.py` (stdlib Python; lee la escena y los PNG
reales; no toca producción). Salida corrida: 17/17 PASS, `exit=0`
(log en `/tmp/ux-fix-149/poc-output.txt`). Resultados que fijan la semántica:

- Tamaños efectivos: Player 48×48 (clip), Coin 32×32 (clip), Goal 48×64
  (clip), Ground 896×32 (imagen 64×32 × escala 14).
- S1 (posiciones autoradas): `proximity(Goal→player) = 532.0px` de gap;
  compare `< 2.0` falso; distancia entre centros 580.04px.
- S2 (teletransporte Player→Goal, escenario Inspector de goldfish):
  collision 1.0; proximity 0.0 < 2.0 dispara **con el threshold builtin
  intacto**.
- S3 (fronteras): gap 1.0 dispara; gap == 2.0 no (estricto); gap 3.0 no;
  centros a 30px con AABBs solapadas ⇒ collision 1.0 y gap 0.0 disparan
  (bajo centros, 30 < 2.0 sería falso: el falsador entre semánticas).
- S4: auto-exclusión (proximity de Player a `player` = MAX) y doble
  emparejamiento por nombre duplicado.
- S5: `"player"`, `" PLAYER "` emparejan `Player`; `hazard` y tag vacío
  inertes fail-closed.

El PoC valida la aritmética y el matching sobre datos reales; no valida
el scheduling Bevy (productor→dirty mismo frame), que es contrato de la
tarea de implementación con su propio test (§8).

## 7. Tareas derivadas recomendadas (no creadas por este spike)

- **D1 (núcleo):** productor `update_positional_sensors` Play+Edit,
  snapshot Resource, método trait con contexto, evaluadores reales,
  poda de caches y fallback de `Name` desde `Entity.name` en ambos spawn.
  Aceptación: checklist §8 ítems 1-6.
- **D2 (superficie):** specs GUI de `target_tag` en ambos sensores (fuera
  `distance` de proximity) en `logicNodeFields.ts`; recetas builtin y
  espejo demo sin campo `distance` + descripción corregida; reescribir
  T19 (`f32::MAX` sin snapshot).
- **D3 (gate):** `actuator.modify_health` debe comprobar trigger como
  `emit_signal`/`set_animation` antes de someter (`logic_evaluator.rs:375-383`).
  Sin esto, tras D1 la receta de salud sometería −1.0 en cada evaluación
  del binding aunque no haya colisión nueva.
- **D4 (consumidor):** dar salida observable a `emit_signal` (log +
  contador en inspector/ring) o retargetar el terminal de la demo a un
  actuador con efecto (`set_animation`/`set_color`). Sin D4, pinchar
  la meta solo se vería como entrada en el ring del sensor.
- **D5 (tests de coste e integración):** escena sintética 500 entidades /
  50 bindings < 1 ms mediana; dos dueños misma receta con valores
  distintos; teletransporte en Edit ⇒ exactamente 1 entrada nueva en el
  ring; quieto 300 frames ⇒ 0 entradas nuevas.
- **D6 (fase 2, opcional):** componente `editor.Tags` para agrupación
  ortogonal al nombre (p. ej. todos los coleccionables sin llamarse igual).
  Solo si el diseño lo quiere; D1 no depende de él.
- **D7 (contenido demo, opcional):** binding de collision en `Coin`
  (`target_tag:"player"`) cuando D4 dé un efecto visible que recibir.

## 8. Checklist falsable para la tarea de implementación

1. Sin snapshot (headless/JS): collision 0.0, proximity `f32::MAX`.
2. Dos dueños con la misma receta a distancias distintas ⇒ valores
   distintos y correctos en cada evaluación.
3. Solape fabricado ⇒ exactamente 1 `SensorEvent`/entrada de ring del
   nodo sensor en ≤1 frame desde el cálculo; estático 300 frames ⇒ 0 nuevas.
4. gap == threshold ⇒ no dispara (`less_than` estricto); AABBs que se
   tocan ⇒ collision 1.0 y proximity 0.0.
5. Tag vacío/ausente ⇒ inerte; el dueño nunca se empareja a sí mismo.
6. En Edit, teletransportar Player sobre Goal vía Inspector ⇒ entrada en
   el ring sin entrar en Play.
7. Coste: productor < 1 ms de mediana con 500 entidades/50 bindings.

## 9. Hipótesis de la ficha frente a evidencia

Nada contradice la ficha: el stub es literal y sin ramas por modo (§3.1),
y el matiz goldfish (constante por configuración, no por geometría) se
confirma en el PoC S0. Lo que la ficha no menciona y condiciona el
resultado: la GUI no puede escribir `target_tag` (§3.8), el `Name` Bevy
no nace de `Entity.name` (§3.9), y los terminales `emit_signal`/
`modify_health` no tienen consumidor en Play (§3.6) — por eso AC2 se
cumple como prototipo aritmético + contrato de ring, y el efecto visible
en la demo requiere D3/D4 además del sensor.
