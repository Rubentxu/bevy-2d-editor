# Animation clips sobre atlas regular (TASK-59, B20-04)

## Alcance

Clips de animación con nombre definidos sobre un atlas regular: el autor
declara fotogramas (rectángulos dentro de la imagen del atlas), una duración
por fotograma y si el clip se repite. La reproducción vive solo en la
previsualización (preview) y es efímera por entidad.

Queda explícitamente fuera el flujo Aseprite completo: sin trim, sin
rotación de fotogramas, sin tags y sin PNG materializado por fotograma. El
importador Aseprite actual sigue aportando metadatos/drafts; un tag podría
convertirse en clip en trabajo futuro, pero no forma parte de esta tarea.

## Modelo de datos (`editor-model::animation_clip`)

- `AtlasRect { x, y, w, h }`: rectángulo en píxeles desde la esquina
  superior izquierda del atlas.
- `AnimationClip { name, atlas, frames, frame_duration_ms, loop }`:
  definición de escena. `atlas` usa el mismo espacio de referencias que
  `editor.Sprite2D.asset`; vacío significa "la imagen del propio sprite".
- `AnimationClip::regular_grid(...)`: genera los rectángulos de una malla
  regular fila a fila con la misma convención que `TilesetMetadata`
  (ancho/alto de tile, columnas, espaciado).
- Lógica pura y testeable: `frame_index_at(elapsed_ms)` avanza por duración,
  envuelve si hay bucle y se queda en el último fotograma si no lo hay;
  `is_finished` marca el fin de los clips sin bucle; `validate` rechaza
  nombre vacío, cero fotogramas, duración cero o fotogramas sin tamaño.

## Persistencia

La lista de clips viaja dentro de `extension_data` de `SceneDocument` bajo la
clave opcional `animation_clips`. Sin la clave, la escena se serializa
exactamente como antes; con clips, nombre, fotogramas, duraciones y bucle
sobreviven a guardar/recargar (la clave se elimina si la lista queda vacía).
Los helpers `animation_clips()` / `set_animation_clips()` /
`upsert_animation_clip()` (reemplaza por nombre) encapsulan el acceso.

## Vinculación entidad → clip

En los valores del componente `editor.Sprite2D`:

- `"clip": "<nombre>"`: clip enlazado (ausente o vacío = sin clip).
- `"clip_auto_play": bool` (por defecto `true`): al entrar en modo Play la
  reproducción arranca sola.

Al spawnear en preview se captura un `AnimationBinding` con la definición,
el nombre enlazado y la apariencia de autoría del sprite (imagen, color,
tamaño), para poder restaurarla al parar.

## Semántica de reproducción (preview)

Estado por entidad (`AnimPlaybackState`: clip, reloj, reproduciendo,
terminado, índice de fotograma); nunca se persiste.

- **Autoría**: sin estado de reproducción, el sprite se ve tal cual fue
  creado (imagen completa o quad de color, sin rectángulo de recorte).
- **Reproduciendo**: se aplica la imagen del atlas del clip y el rectángulo
  del fotograma vigente; el reloj avanza con el tiempo del frame.
- **Bucle**: al acabar el último fotograma vuelve al primero.
- **Sin bucle**: al acabar se queda en el último fotograma (terminado, sin
  seguir avanzando). No vuelve a autoría hasta parar.
- **Parar** (`stop_animation_clip` o salir de Play): se descarta el estado y
  el sprite vuelve exactamente a su aspecto de autoría.
- **Independencia**: dos entidades con la misma definición tienen relojes
  separados; parar, buscar o iniciar una no afecta a la otra.
- Controles efímeros por entidad vía puente WASM: `start_animation_clip`,
  `stop_animation_clip`, `seek_animation_clip`, `get_animation_state`.
  `set_animation_clip` (cambiar a otro clip definido) es el puerto de la
  intención `SetAnimation` para TASK-60: la cola de intents ya se drena en
  el sistema de reproducción, pero el evaluador lógico no la emite todavía.

## Autoría

Sección "Animation" en el Inspector para la entidad seleccionada con
`Sprite2D`: elegir clip enlazado, crear un clip nuevo desde una malla
regular (nombre, tile, columnas, espaciado, cantidad de fotogramas,
duración, bucle) con enlace automático, y Play/Stop inmediato. Las
operaciones de escritura usan el puente WASM (`upsert_animation_clip`,
`set_sprite_animation_clip`), que valida la definición y marca la escena
como sucia para el siguiente guardado.

## Residuales

- Tags/trim/rotación Aseprite y PNG por fotograma: fuera (ver alcance).
- Sin `SetAnimation` desde lógica: lo implementa TASK-60 sobre el puerto
  `AnimRequest::SetClip`.
- Edición del clip solo por regeneración de la malla regular (crear de
  nuevo con el mismo nombre reemplaza); no hay editor de rectángulos sueltos.
