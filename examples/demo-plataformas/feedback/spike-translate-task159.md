# SPIKE TASK-159 — `actuator.translate` utilizable: decisión

Base: `e392780 chore(backlog): mark TASK-149 TASK-159 spikes in progress`.
Alcance de este spike: solo decisión. Sin cambios en código de producción,
sin tocar `backlog/`, sin push/PR. PoC y notas en `/tmp/ux-fix-159/`.

## Veredicto en una línea

Viable sin sensor Vec2 nuevo: cambiar el contrato del nodo al patrón ya
dominante en recetas — entrada `trigger: Action`, Vec2 absoluto derivado de
dos campos escalares editables `x`/`y` en el propio actuador — y el arrastre
de conexiones ya funciona hoy (evidencia en CI); el fallo F-10 fue técnica
de automatización, no ausencia de implementación.

## Resumen de la decisión

1. **Semántica Vec2: posición absoluta destino** `(x, y)` en unidades de
   `Transform.translation`, asignada —no acumulada— una vez por evaluación
   disparada. Es lo que el consumidor de Play ya implementa hoy.
2. **Puerto de entrada: `trigger: Action`** en vez de `vector: Vec2`.
   Salida `done: Action` (passthrough), como `actuator.apply_impulse` y
   `actuator.modify_health`. El Vec2 se deriva en el submit desde
   `field_values`, no viaja por el grafo.
3. **Campos GUI: dos specs `number` existentes**, `x` e `y` (etiquetas
   «Position X» / «Position Y», defaults `0`). Cero kinds nuevos en frontend.
4. **Submit gateado**: solo se emite `translation` si el trigger disparó
   (`Action` no vacía o `Bool(true)`, patrón de `actuator.set_animation`).
   Sin arista o con trigger vacío: no-op, nunca snap al origen.
5. **Nombre visible**: `display_name` «Translate» → «Set Position» en una
   tarea derivada (`node_type_id` se mantiene; ningún grafo publicado usa
   el nodo, ver §Evidencia E7).
6. **Drag humano**: ruta actual, sin cambios funcionales. Pasos en §Drag.

## Evidencia de código (estado actual)

### E1. Hoy el Vec2 es un passthrough sin configuración

`TranslateEvaluator` (`crates/editor-bevy/src/logic_evaluator.rs:842-854`)
ignora el nodo (`_node`) y reenvía `inputs.first()`, con default
`Vec2 { 0.0, 0.0 }` si no hay inputs. No lee ningún `field_values`.
Su descriptor (`logic_evaluator.rs:532-552`) declara entrada
`vector: Vec2` y salida `done: Vec2`.

El submit (`submit_actuator_outputs_from_node`, `logic_evaluator.rs:345`)
solo deriva el valor desde `field_values` para cuatro actuadores de receta
(`apply_impulse` :354, `modify_health`, `emit_signal`, `set_animation`).
`actuator.translate` cae en el despacho estándar (:440): campo bus
`"translation"`, valor = salida del evaluador sea del tipo que sea.

### E2. Ningún productor Vec2 existe en el catálogo

Enumeración del registro (PoC P1, §PoC): la única salida `Vec2` de los
14 descriptores built-in es `actuator.translate.done`. Sensores:
`always`→Bool, `key_pressed`/`animation_marker`→Action,
`collision`/`proximity`→Float. Controladores: Bool o Action.
Conectar cualquier nodo actual a `vector: Vec2` es siempre
`InvalidPortType` en `validate_edge_port_types`
(`crates/editor-model/src/logic_validation.rs:120`, mensaje :203) —
pero el runtime no lo impone: `gather_input_values`
(`logic_evaluator.rs:281-306`) entrega los valores por arista sin mirar
tipos ni nombres de puerto. PoC P2 lo demuestra en un solo grafo:
validación roja (`bool vs vec2`) y evaluación `Ok` emitiendo
`translation = Bool(true)` al bus.

### E3. Hoy `field_values` en translate no hace nada; desconectado emite (0,0)

PoC P3: nodo translate con `field_values {"x":50,"y":60}` y sin aristas →
bus `translation = Vec2{0,0}`. Y ese `(0,0)` no es inocuo: el consumidor
de Play lo aplicaría como teleport al origen (E4). La GUI lo confirma:
`logicNodeFields.ts:17` lista `actuator.translate` entre los tipos que
«read no `field_values`», y el inspector muestra «This node type has no
editable fields» (`LogicGraphEditor.tsx:953`, captura 45 de TASK-144).

### E4. En Play, `translation` Vec2 ya es asignación absoluta (la semántica a conservar)

`apply_single_output` (`crates/editor-bevy/src/actuator_bus.rs:102-110`):
`Vec2{x,y}` → `t.translation.x = *x; t.translation.y = *y`;
`Float` → solo X. Otros tipos: no-op silencioso (por eso el
`Bool(true)` de E2 no mueve nada). PoC P4: desde `(10,10)`, Vec2
`(120,-40)` deja el Transform en `(120,-40,0)` —no `(130,-30)`, no delta—
y una segunda emisión `(5,5)` reemplaza, no acumula.
El patrón del bus es consistente: `rotation` y `scale` también son sets
absolutos; los deltas tienen nombre propio (`health_delta`, `impulse`).

### E5. En Edit, el mismo bus significa otra cosa (divergencia a corregir en derivada)

`apply_actuator_outputs_in_preview`
(`crates/editor-bevy/src/preview_runtime.rs:3007`) ignora el campo salvo
`animation`: todo `Vec2` entrante hace `velocity.linvel += (x,y)`
(:3077-3085), y ningún sistema integra `Velocity` a `Transform`.
Mismo grafo = teleport en Play, velocidad fantasma en Edit. Etiquetado:
inferido-en-código (no ejecutado en PoC; ver §Limitaciones).

### E6. Convertir a trigger+campos sigue el patrón dominante, no inventa uno

| Actuador | Entrada | Valor real desde | Gate en submit |
|---|---|---|---|
| `apply_impulse` | Action | `direction`+`force` (`logic_evaluator.rs:354`) | no (emite siempre; hueco Q1d goldfish) |
| `modify_health` | Action | `delta` (`:377`) | no |
| `emit_signal` | Action | `signal_id` (`:390`) | sí, Action no vacía |
| `set_animation` | Action | `clip` (`:408`) | sí, Action no vacía o Bool(true) |
| `translate` (propuesto) | Action | `x`+`y` | sí, patrón `set_animation` |

Todos los actuadores de receta aceptan Action y derivan su payload de
`field_values` en el submit. `translate` es el único actuador con puerto
de datos tipado y sin campos: es la excepción, no la norma.

### E7. Coste de cambiar el contrato: bajo

Ninguna receta (`crates/editor-bevy/recipes/*.json`), ningún grafo de la
demo (`examples/demo-plataformas/logic-graphs/`) ni ningún spec frontend
usa `actuator.translate`. Solo los tests internos T5/T6/T12 de
`logic_evaluator.rs` lo usan como nodo final decorativo —T5/T6 incluso
cablean `to_port: "trigger"`, puerto que no existe en el descriptor— y
T12 (:2098) asserts literalmente el passthrough Bool erróneo. Cambiar
`Vec2`→`Action` obliga a reescribir T12 en la tarea derivada; no migra
ningún grafo de usuario conocido.

### E8. La maquinaria GUI para campos escalares ya existe entera

- Tipos: `NodeFieldKind = "text" | "number" | "select" | "boolean"`
  (`frontend/src/components/logicNodeFields.ts:23`). No hay kind Vec2 y
  no hace falta.
- Specs: `NODE_FIELD_SPECS` por tipo (:44-58 para `apply_impulse`:
  select+number que en Rust sintetizan un Vec2). Añadir translate =
  dos entradas `number`.
- Siembra al crear: `onPaletteAdd` (`LogicGraphEditor.tsx:427-446`)
  escribe los defaults de las specs en `field_values` del nodo nuevo.
- Render+guardado: `renderNodeField` (:664+) pinta un input number por
  spec; `saveNodeField` (:468+) parsea y despacha
  `SetNodeField { field_path: [spec.name], value }`. El backend aplica
  `set_field_path_vec` sobre `serde_json::Value` arbitrario
  (`crates/editor-model/src/logic_operation_log.rs:426-439`): acepta
  claves nuevas sin cambios.
- Por eso la forma en disco es plana `{"x": …, "y": …}` y no
  `{"vector": {"x": …, "y": …}}`: todo el editor de nodos asume un
  escalar por spec; un objeto Vec2 exigiría kind nuevo + render
  compuesto + guardado compuesto (alternativa B descartada).

## Drag de conexiones: ruta humana y evidencia

### Ruta para una persona (GUI actual)

1. Modo **Logic** → RecipePicker → **Start from blank graph**
   (`recipe-blank-btn`), o abrir un grafo de receta existente.
2. Paleta lateral: clic en el botón real de cada nodo
   (`logic-palette-item-sensor.key_pressed`,
   `logic-palette-item-actuator.translate`). Son `<button>` operables
   por teclado (`LogicGraphEditor.tsx:882+`); el clic añade y selecciona.
   TASK-144 observó esta vía funcionando por clic (capturas 44/45).
3. Con la decisión implementada: inspector del nodo (panel derecho de
   260 px, o overlay en narrow) → inputs «Position X/Y»
   (`logic-node-field-x`, `logic-node-field-y`), commit al perder foco.
4. **Arrastrar la conexión**: mousedown en el handle derecho (salida)
   del sensor, mover hasta el handle izquierdo (entrada) de Translate
   y soltar. React Flow dispara `onConnect`
   (`LogicGraphEditor.tsx:386-413`) → dispatch `ConnectPorts` →
   arista persistida (OPFS vía hook), deshacible, con banner visible si
   es auto-conexión. Cada handle es un `<Handle>` por puerto del
   descriptor (`LogicNodeView`, :82-121): input `Position.Left`,
   output `Position.Right`, `id = port_id`.

### Por qué el «0 aristas en 2 intentos» de F-10 no refuta la ruta

La técnica exacta de aquel intento sintético no quedó registrada
(`examples/demo-plataformas/FRICTION.md` F-10: «el arrastre de conexión
por ratón sintético no creó aristas en 2 intentos»). En cambio, tres
specs Playwright en repo arrastran handles de verdad contra esta misma
superficie y asertan la arista en el grafo del bridge
(`get_logic_graph`):

| Spec | Técnica de drag | Aserción de arista |
|---|---|---|
| `task67-logic-node-fields.spec.ts:155-193,406` | `handleCenter` por `[data-handleid]` en el nodo nth + `scrollIntoViewIfNeeded` + `mouse.move(steps:25)` + espera 500 ms | `fired → trigger` conecta; auto-drag → 0 + error visible |
| `task73-direct-logic-binding.spec.ts:188-232,456` | misma + poll hasta `.react-flow__connection-path` > 0 antes de soltar | `fired → trigger` conecta y el circuito dispara en Play |
| `task81-logic-delete-disconnect.spec.ts:68-97,159-195` | misma técnica (espera fija 500 ms) | edges length 1; tras disconnect 0; persiste reload |

Las tres tareas están `Done` (67, 73, 81) con evidencia CI verde en su
cierre y siguen cableadas en el gate completo:
`pipelines/ci/full.pipeline.kts:173-186` (`bld e2e npx playwright test
--config=playwright.task67/73/81.config.ts`). Es el «equivalente
fiable» que pide la AC1: mouse real de Playwright (eventos confiables
que React Flow sí procesa), no eventos DOM sintéticos ni `dragTo`
sobre centros de nodo. Receta reproducible para la spec derivada de
este nodo: `/tmp/ux-fix-159/drag-connect-recipe.ts.txt`.

Declarado sin maquillar: **ningún humano arrastró una conexión en esta
sesión de spike** y ninguna de esas specs se re-ejecutó aquí (sin
`bld e2e` por contrato de coste, §Limitaciones). La afirmación es:
el gesto está implementado, está ejercitado por specs en CI, y el
fracaso F-10 es compatible con mala técnica (handles pequeños sin
etiqueta, en el borde del nodo: `LogicNodeView` solo fija `top %`,
sin tamaño ni label por puerto) — no con ausencia de implementación.
La spec derivada (D-T4) debe re-ejecutar el gesto contra el handle
`trigger` de translate para cerrar AC1 en fresco para este nodo.

### Fricción humana restante (no bloqueante)

Los handles no muestran el nombre del puerto (`pressed`, `trigger` son
invisibles; solo se distinguen por lado: izquierda entrada, derecha
salida) y usan el tamaño por defecto de xyflow. Una persona nueva debe
adivinar qué punto es qué. Recomendado como micro-tarea derivada
(D-T5), no como prerrequisito: la ruta funciona sin ella, pero su
criterio falsable es «persona nueva conecta `pressed → trigger` sin
ayuda externa al primer intento».

## Decisión detallada: contrato propuesto para `actuator.translate`

Cambios exactos que la tarea de implementación debe hacer (este spike no
los hace):

**Rust — descriptor** (`logic_evaluator.rs:532-552`): entrada
`{ port_id: "trigger", value_type: Action, display_name: "Trigger" }`;
salida `{ port_id: "done", value_type: Action, display_name: "Done" }`;
`display_name: "Set Position"` (opcional pero recomendado).

**Rust — evaluador**: passthrough del primer input a `done`, clonando
`ApplyImpulseEvaluator` (sin leer campos; el valor ya no viaja por aquí).

**Rust — submit** (`submit_actuator_outputs_from_node` :345): nuevo brazo
`"actuator.translate"` junto al de `apply_impulse` (:354), con gate como
`set_animation` (:408-411):

```rust
"actuator.translate" => {
    let triggered = matches!(outputs.first(), Some(PortValue::Action(s)) if !s.is_empty())
        || matches!(outputs.first(), Some(PortValue::Bool(true)));
    if triggered {
        let x = node.field_values.get("x").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        let y = node.field_values.get("y").and_then(|v| v.as_f64()).unwrap_or(0.0) as f32;
        submit_actuator_output(entity, "translation", PortValue::Vec2 { x, y });
    }
    return;
}
```

Sin cambios en el consumidor de Play: el brazo `"translation"` de
`actuator_bus.rs:102-110` ya asigna absoluto. Sí toca a la tarea derivada
de paridad Edit (D-T3): en `preview_runtime.rs:3077-3085`, las salidas con
`field == "translation"` deben ir al `Transform` en absoluto —no a
`Velocity`—, o el set solo será observable en Play.

**Frontend — campos** (`logicNodeFields.ts`): entrada nueva

```ts
"actuator.translate": [
  { name: "x", label: "Position X", kind: "number", defaultValue: 0 },
  { name: "y", label: "Position Y", kind: "number", defaultValue: 0 },
],
```

y retirar `actuator.translate` de la lista de «sin campos» del comentario
(:17). Sin tocar `LogicGraphEditor.tsx`: siembra, render y guardado ya
cubren specs `number` (E8). Grafo propuesto completo:
`/tmp/ux-fix-159/proposed-graph-fixture.json`
(`sensor.key_pressed{ArrowRight}.pressed → actuator.translate{x:120,y:-40}.trigger`).

**Semántica cerrada**: `(x, y)` = posición destino en unidades del mundo
(editor `Transform2D.translation`), asignada una vez por evaluación
disparada. No es delta, no es velocidad, no escala con `dt`. Idempotente:
re-evaluar el mismo grafo deja la entidad en el mismo sitio (PoC P4).

**Productores válidos tras el cambio**: `key_pressed.pressed` (Action),
`animation_marker.fired` (Action), `compare.result` (Action),
`gate.out` (Action). `sensor.always.tick` (Bool) sigue marcando
`InvalidPortType` contra `trigger: Action` en validación, aunque el gate
de runtime acepta `Bool(true)`; se documenta como residual conocido, no
como vía recomendada. Si la tarea derivada quiere `always` válido, debe
decidirlo explícitamente (excepción de validación solo para puertos
trigger de actuadores) y asertarlo en test —no ambas cosas a medias.

**Alcance honesto**: esto hace el nodo *utilizable* (set position por
trigger: teleport, snap, spawn-placement, paso discreto si el productor
dispara por pasos). No hace caminar continuo con tecla mantenida: faltan
el productor `SensorEvent` de teclado en Play, el fix del gate
(`inputs[1]`, goldfish Q1d) y cualquier integrador — tareas hermanas de
la Prioridad 1 de TASK-144, fuera de este spike. Afirmar lo contrario
sería repetir el error de «campos X/Y solos = movimiento» (ver §Hipótesis).

## Alternativas descartadas

**A. Sensor constante Vec2 nuevo** (`sensor.constant`/`sensor.vector`
con X/Y). Necesita los mismos campos escalares en ese sensor, más
descriptor, evaluador y cableado extra; el grafo mínimo pasa a 3 nodos
(`always → constant → translate`) y sigue sin resolver semántica ni la
divergencia Edit. Se descarta por coste sin beneficio. Si un día existe
un productor Vec2 *dinámico* (p. ej. posición de otra entidad), se
rescata entonces como sensor nuevo sin tocar esta decisión.

**B. Kind `vec2` único en frontend.** Exige kind nuevo en
`NodeFieldKind`, render compuesto de dos inputs, guardado compuesto
`{x, y}` y siembra objeto. Todo el editor asume un escalar por spec
(E8). Dos specs `number` reutilizan el 100 % de la maquinaria.
Descartada.

**C. Híbrido: puerto Vec2 actual + fallback a `field_values` si el
puerto viene vacío.** Ambigüedad irresoluble: `gather_input_values`
entrega `Action("")` si hay arista mal tipada y nada si no la hay, así
que «vacío» no distingue ausencia de intención `(0,0)`. Y la validación
seguiría marcando inválido todo productor real. Descartada.

**D. Semántica delta («move by») con `+=`.** El verbo «translate» lo
sugiere, pero: el consumidor Play actual asigna (`actuator_bus.rs:102`),
el campo bus `translation` es set como `rotation`/`scale`, y un delta
sin `dt` ni integrador acumula por cada evaluación (spawn + cada
re-dirty) de forma dependiente del despacho —inestable y no falsable de
forma limpia—. Si UAT pide paso-por-pulsación, la vía es un nodo o
campo separado con nombre explícito (`actuator.move_by` /
`translation_delta` con `+=`), no sobrecargar este. Descartada para v1;
queda como falsación abierta en §Criterios.

**E. Retirar el nodo del catálogo visible** (opción del goldfish). Viable
pero desperdicia el consumidor Play ya implementado y testeado a nivel
bus (`actuator_parity.rs`, 5 tests en verde) y el único actuador de
posición; el coste de corregir el contrato es bajo porque ningún grafo
publicado lo usa (E7). Descartada salvo que la implementación supere lo
estimado en D-T1.

**F. Dejar el puerto Vec2 y documentar «montar el JSON a mano».** No es
utilizable por una persona en la GUI: contradice el objetivo de la ficha.

## Criterios falsables (para la tarea de implementación)

- **F1 Validación**: `key_pressed{ArrowRight}.pressed → translate.trigger`
  valida con 0 issues. `always.tick → translate.trigger`: o bien 0 issues
  (si se decide coerción Bool→trigger) o bien exactamente un
  `InvalidPortType` documentado — el test aserta una sola de las dos.
- **F2 Bus**: con trigger `Action("pressed")` y campos `x=120, y=-40`,
  la evaluación emite exactamente 1 salida
  `{field: "translation", Vec2{120,-40}}` con el `entity_bits` correcto.
  Con `Action("")` o sin arista: 0 salidas (nunca snap a `(0,0)`).
- **F3 Consumidor Play**: entidad en `(10,10)` + salida F2 → Transform
  `(120,-40,0)`; re-evaluar el mismo grafo → sigue `(120,-40,0)`,
  no `(240,-80)` (idempotencia de la asignación absoluta).
- **F4 Paridad Edit**: el mismo binding en preview deja el Transform en
  `(120,-40,0)` y `Velocity.linvel` intacta en `(0,0)`.
- **F5 Campos GUI**: añadir Translate desde paleta siembra
  `field_values {"x":0,"y":0}`; inputs `logic-node-field-x/y` visibles;
  teclear `120` + blur persiste `x == 120` vía `SetNodeField`; texto no
  numérico muestra error visible y no despacha.
- **F6 Drag fresco**: spec Playwright con la receta de §Drag arrastra
  `pressed → trigger`, aserta exactamente 1 arista con esos endpoints
  en `get_logic_graph`, y la arista persiste tras reload.
- **F7 Sin regresiones**: las 3 recetas built-in siguen validando con
  0 issues; T12 reescrito (fuera el assert de passthrough Bool); el
  enumerado del registro ya no muestra ningún puerto Vec2 de entrada.
- **F8 Falsación de la decisión**: si en UAT una persona espera que
  «Translate» sume un paso por pulsación y F3 (set absoluto) se percibe
  como incorrecto, la decisión D cae y corresponde la alternativa D
  (nodo move-by separado), no parchear la semántica de este nodo.

## Tareas derivadas recomendadas (no creadas por este spike)

- **D-T1 Núcleo Rust** (pequeño-medio): descriptor trigger/done Action,
  evaluador passthrough, brazo de submit gateado con `x`/`y`, reescritura
  de T12 y tests F1/F2/F7. Ficheros: `logic_evaluator.rs` (+ tests).
- **D-T2 Campos GUI** (pequeño): specs `x`/`y` en `logicNodeFields.ts` +
  spec Playwright F5 (siembra, guardado, error visible). Sin tocar
  `LogicGraphEditor.tsx`.
- **D-T3 Paridad Edit** (medio): ruta `field == "translation"` a Transform
  absoluto en `apply_actuator_outputs_in_preview`; verificar que las
  entidades preview tienen `Transform` alcanzable por la query. Test F4.
- **D-T4 Drag fresco** (pequeño, puede viajar con D-T2): spec Playwright
  F6 con la receta de `/tmp/ux-fix-159/drag-connect-recipe.ts.txt`
  contra el handle `trigger`.
- **D-T5 Handles legibles** (micro, opcional): label de puerto junto a
  cada handle y/o área de agarre mayor en `LogicNodeView`.
- **D-T6 Hermanas fuera de alcance**: productor `SensorEvent` de teclado
  en Play, fix gate `inputs[1]`, nodo move-by si F8 lo pide. Ya trazadas
  en goldfish TASK-146 Q1 (P1); no duplicar aquí.

Orden sugerido: D-T1 → D-T2+D-T4 → D-T3. D-T5 cuando haya hueco de GUI.

## PoC ejecutada (caracterización, en /tmp)

Artefactos: `/tmp/ux-fix-159/poc_translate_characterization.rs` (test de
integración temporal, retirado del worktree tras correr —no forma parte
del entregable commiteado—), `/tmp/ux-fix-159/poc-run.log`,
`/tmp/ux-fix-159/proposed-graph-fixture.json`,
`/tmp/ux-fix-159/drag-connect-recipe.ts.txt`.

Comando: `bld rust cargo test -p editor-bevy --test spike159_poc -- --test-threads=1 --nocapture`

```
P1 Vec2 outputs in registry: ["actuator.translate.done"]
P2 validation: InvalidPortType "port type mismatch: 'bool' vs 'vec2' on edge s -> t"
P2 bus: ActuatorOutput { entity_bits: 4242, field: "translation", value: Bool(true) }
P3 bus: ActuatorOutput { entity_bits: 777, field: "translation", value: Vec2 { x: 0.0, y: 0.0 } }
P4 after Vec2(120,-40) from (10,10): Vec3(120.0, -40.0, 0.0)
P4 after Vec2(5,5): Vec3(5.0, 5.0, 0.0)
test result: ok. 4 passed; 0 failed
```

Corroboración independiente con tests existentes del repo:
`test_end_to_end_actuator_pipeline` (lib) → 1 passed;
`actuator_parity` → 5 passed. Ambos bajo `bld rust`, focalizados.

Nota de método (hallazgo menor de la PoC): el P4 inicial vía
`App::add_systems + update` no drenaba el bus — el executor
multihilo ejecutó el sistema en otro hilo (probe en ThreadId(66) vs
main ThreadId(2)) donde la sesión `thread_local` de `ports.rs` no está
instalada y `drain_actuator_outputs` es no-op. En WASM (un hilo) no
aplica. La PoC lo resolvió ejecutando el consumidor vía `SystemState`
en el hilo del test. Declarado por si la tarea derivada escribe tests
nativos de este sistema: ese es el patrón a seguir.

La PoC caracteriza el comportamiento *actual*; no puede prototipar la
propuesta sin tocar producción (fuera del contrato de este spike). El
«prototipo que mueva una entidad» de la ficha queda así cubierto hasta
el Transform en Play a nivel sistema (P4), y cerrado end-to-end en GUI
por D-T1…D-T4.

## Hipótesis de la ficha: qué se sostiene y qué no

La ficha (origen SS5.13 goldfish) planteaba: «campos X/Y solos no crean
un movimiento construible; decidir productor o retirar el nodo» y dejaba
el gesto humano de conexión como experimento sin probar.

- **Se sostiene** en su mitad negativa, y la PoC la hace literal:
  campos X/Y sobre el puerto Vec2 actual serían inertes (P3: ya existen
  en `field_values` de prueba y se ignoran; P1: ningún productor;
  P2: validación roja con runtime que emite Bool inútil).
- **Se refina la salida**: la disyuntiva «productor Vec2 nuevo o
  retirar» omitía la tercera vía que el propio código ya usa en cuatro
  actuadores —trigger Action + payload en `field_values` del actuador—
  que es la decidida aquí. No hace falta ningún sensor nuevo.
- **No se sostiene** que el drag esté sin probar como bloqueo: TASK-67,
  TASK-73 y TASK-81 lo ejercitan en CI sobre esta misma superficie
  (§Drag). El experimento abierto era válido en el momento de TASK-144;
  hoy la evidencia automatizada existe y el pendiente honesto es solo
  la re-ejecución fresca contra este nodo (D-T4) y la prueba con
  humano real, que este spike no puede aportar.

## Limitaciones de este spike

- Sin humano real y sin re-ejecución `bld e2e` de las specs de drag:
  la AC1 se apoya en evidencia heredada en CI (tareas 67/73/81 Done,
  gate completo las incluye), etiquetada como tal; no observada en
  esta sesión.
- Divergencia Edit (E5) inferida-en-código, no ejecutada: la PoC no
  montó el sistema de preview (requiere binding + query completas).
  D-T3 debe confirmarla con F4 antes de tocarla.
- Sin prototipo GUI en Play de la propuesta (prohibido tocar producción
  en este spike): cubierto a nivel evaluator→bus→consumidor (P2+P4).
- Coste de implementación estimado a ojo desde el código; D-T1 puede
  encontrar fricción en el registro del grafo para evaluación
  (`register_logic_graph_wasm`, residual ya conocido de TASK-67/73)
  que este spike no ejercitó vía GUI.

## Mapeo a criterios de aceptación de la ficha

- **AC1 (evidencia de drag creando una arista)**: equivalente fiable
  existente en CI + receta reproducible en `/tmp`; sin humano en esta
  sesión (declarado). Re-ejecución fresca para este nodo = D-T4 (F6).
- **AC2 (decisión sobre campos Vec2 o sensor)**: campos escalares
  `x`/`y` en el actuador + trigger Action; sensor Vec2 descartado (§A).
  Semántica absoluta fijada con evidencia E4/P4 y falsable en F8.
