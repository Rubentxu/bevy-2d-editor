# Animación × lógica: cambio de clip y eventos de marcador (TASK-60, B20-05)

## Alcance

Conecta la lógica existente con la reproducción de clips de TASK-59 en ambos
sentidos: una intención de lógica cambia el clip en runtime
(`actuator.set_animation` → `SetAnimation`) y un marcador temporizado del
clip emite un evento que la lógica consume (`sensor.animation_marker`).
Sin exportaciones (TASK-62) y sin ampliar la creación de SceneInstance
desde UI.

## Cableado (patrón existente, sin canal paralelo)

- **Emisión**: `actuator.set_animation` se registra en el mismo registro de
  evaluadores que sus vecinos (descripción + evaluador passthrough +
  derivación en `submit_actuator_outputs_from_node`, como
  `apply_impulse`/`modify_health`). Cuando su entrada disparadora fired
  (`Action` no vacía, p. ej. `sensor.animation_marker` o
  `controller.compare`, o `Bool(true)` de `sensor.always`), somete
  `field="animation"`, `Action(clip)` al bus de actuadores de sesión,
  donde `clip` sale de `field_values["clip"]`.
- **Consumo**: dos consumidores reales, espejo el uno del otro —
  `apply_actuator_outputs` en modo Play y
  `apply_actuator_outputs_in_preview` en modo edición. Ambos resuelven la
  entidad por `entity_bits` → `SceneStableId` y encolan
  `AnimRequest::SetClip` en la cola que TASK-59 dejó drenando en
  `advance_animation_clips`. En edición el enrutado es estrictamente por
  `entity_bits`: el drenado por binding nunca consume el cambio de otra
  entidad.
- **Spawn de autoría**: `spawn_entity` ahora parsea `editor.LogicBinding`
  igual que `spawn_preview_entity` (hijos de instancia) e inserta
  `LogicBinding` + `Velocity`. Antes lo ignoraba, así que una entidad de
  autoría con clip enlazado jamás evaluaba lógica en preview; sin este
  cableado mínimo la intención no tenía emisor posible sobre esas
  entidades.
- **Evento marcador → lógica**: al cruzar un marcador, el sistema de
  reproducción (1) encola el cruce en el recurso `AnimationPlayback`
  del mundo dueño, identificado por actor, clip, marcador y
  secuencia monótona por mundo (TASK-730; antes era una lista
  thread-global solo por nombre), (2) dispara el `SensorEvent`
  existente, cuyo observador `mark_bindings_dirty` marca sucia la
  binding de esa entidad, y (3) la siguiente evaluación (Play o
  preview de edición, ordenada tras el sistema de reproducción)
  corre `sensor.animation_marker` contra la fuente ya filtrada al
  actor dueño: consume **una** ocurrencia que casa con su
  `field_values["marker"]` (y `field_values["clip"]` si lo nombra)
  y emite `Action("fired")` (o `Action("")` si no hay nada
  pendiente suyo); el resto vuelve a la cola del mundo.

## Modelo de marcador

`AnimationMarker { name, elapsed_ms }` dentro de `AnimationClip.markers`
(opcional, clave omitida al serializar si está vacía: las escenas
heredadas sin marcadores cargan y guardan exactamente como antes).
`validate` exige nombre no vacío, nombres únicos por clip y
`elapsed_ms` dentro del ciclo del clip.

## Semántica temporal (decisiones)

El cruce se calcula con la función pura
`AnimationClip::marker_crossings(prev_ms, new_ms)` sobre el avance
natural del reloj, con intervalo semiabierto `(prev, new]`:

- **Pausa** (`pause_animation_clip`/`resume_animation_clip`, nuevos
  requests en la misma cola): el reloj se congela en su sitio; mientras
  está pausado no se emite nada y `elapsed_ms` no cambia. Al reanudar se
  continúa desde el tiempo congelado: el próximo cruce natural emite
  con normalidad (ni se pierde ni se dispara al reanudar).
- **Bucle**: una emisión por vuelta. Los instantes de evento son
  `k·ciclo + elapsed_ms` para cada vuelta `k`; un avance que abarca
  varias vueltas (hitch de frame grande) emite una por vuelta cruzada,
  en orden. Un marcador en `0` emite en cada wrap, nunca al arrancar.
  Clips sin bucle: cada marcador emite como mucho una vez.
- **Salto temporal grande (seek)**: **ninguna emisión**. Buscar es un
  teletransporte del reloj, no una reproducción: los marcadores saltados
  no suenan, ni uno ni varios; el instante destino se convierte en la
  nueva base `prev` y solo el siguiente cruce natural (p. ej. tras el
  siguiente wrap en un clip en bucle) emite. Es determinista y evita
  ráfagas espurias al arrastrar la línea de tiempo.
- **Parar/iniciar/cambiar de clip** reinician el contador de disparos;
  **seek conserva** el contador acumulado de la reproducción en curso.

Superficie observable: `get_animation_state` expone `marker_fires` y
`last_marker` además de clip/frame/reloj/playing.

## Diagnósticos (sin clip o sin consumidor)

Nunca un cambio silencioso; todo no-op avisa por el canal de consola ya
existente (`warn_animation_clip` → `console.warn`):

- Clip no definido en la escena: aviso al drenar `SetClip` (ya previsto
  en TASK-59), la reproducción en curso queda intacta.
- Entidad destino sin `AnimationBinding` (ningún clip enlazado) o sin
  `SceneStableId`: aviso del consumidor en Play y en edición.
- `actuator.set_animation` con nombre de clip vacío: aviso al someter.
- Pausar/reanudar sin reproducción viva: aviso al drenar.

## Residuales honestos

- TASK-730 cerró el residual por nombre: los cruces viven en el
  `AnimationPlayback` de cada mundo y solo se consumen desde la
  fuente filtrada al actor dueño (sin tocar el trait
  `NodeEvaluator`, como el overlay de sensores posicionales de
  TASK-161). La salida de Play y el olvido de estados descartan los
  cruces no consumidos de su ámbito.
- `PreviewActuatorOutput::SetAnimation` queda como forma histórica de la
  intención; la vía realizada es el campo de bus `"animation"`, igual
  que `translation`/`color`/`impulse` de sus vecinos.
- Sin editor visual de marcadores: se crean vía JSON/modelo (la spec de
  Playwright los siembra en la escena). La autoría UI de marcadores no
  forma parte de esta tarea.
