# Exportación a consumidor Bevy: presets, clips y eventos (TASK-62)

## Alcance

Extiende el subconjunto exportable de TASK-61 (`image`, transform,
color, anchor) con la superficie visual del personaje de TASK-58/59/60.
El módulo generado sigue siendo un único `.rs` autocontenido que el
consumidor compila y ejecuta; la evidencia vive en el harness
(`scene_character_generated.rs`, fijado byte a byte por
`code_export_character_sample.rs` y ejecutado por `export_character.rs`),
no en un golden de texto.

## Presets de material (TASK-58)

- Se emiten como componentes reales `SpriteMaterial<S>` con los mismos
  parámetros uniformes que preview: Flash
  `Vec4(intensity, 0, 0, 0)` y Dissolve `Vec4(threshold, edge_width, 8.0, 0)`
  (binding 20).
- Las fuentes WESL generadas son las del preview, incluidas verbatim
  (`crates/editor-bevy/src/shaders/sprite_flash.wesl` /
  `sprite_dissolve.wesl`); un único fichero no puede arrastrar assets
  hermanos, así que viajan como constantes y el generado
  `PresetMaterialsPlugin` las registra con ids UUID estables junto a los
  `SpriteMaterialPlugin` correspondientes, igual que el registro de
  preview. `ScenePlugin` añade ese plugin cuando hay presets.
- Espejos CPU (`flash_mix_color`, `dissolve_fragment`, …) reproducen la
  matemática del shader (mezcla hacia blanco; ruido de valor con
  descarte bajo el umbral y banda de borde) para consumidores y tests
  sin GPU. El harness no tiene renderer: verifica los assets de material
  con sus parámetros, el registro del shader y la ejecución de los
  espejos sobre valores de píxel; la ejecución GPU del shader no se
  ejerce en headless (residual explícito).
- Diagnósticos como en preview: preset no soportado o preset sin imagen
  ⇒ `ExportWarning` visible y sin material; nunca silencio.

## Clips y eventos (TASK-59/60)

- Las definiciones válidas de `animation_clips` se emiten como datos
  (`SpriteClip` en `CLIPS`): fotogramas, duración por fotograma y bucle.
  El sistema generado `advance_animations` avanza `Sprite.rect`/imagen
  desde `Time` con la misma semántica de `frame_index_at`/`is_finished`
  del modelo (bucle envuelve; no-bucle sujeta el último fotograma y
  termina).
- La vinculación por entidad usa las mismas claves que preview
  (`clip`, `clip_auto_play`, auto-play por defecto verdadero): sin
  auto-play la entidad conserva su sprite autorado hasta que el
  consumidor ponga `playing: true`.
- Los marcadores con nombre cruzan con la semántica `(prev, new]` del
  modelo (una emisión por vuelta en bucle) y se publican como mensaje
  Bevy `AnimationMarkerFired { entity, clip, marker }`, observable por
  cualquier `MessageReader` del consumidor. No se ejecuta ningún
  `LogicGraph`.
- Clips inválidos (`validate`), duplicados (gana la primera definición),
  `animation_clips` malformado y bindings a clips inexistentes se
  diagnostican en `ExportWarning` y se omiten de forma declarada.

## Fuera del subconjunto (avisos, nunca compatibilidad aparente)

- `editor.LogicBinding` / lógica arbitraria: aviso explícito; el
  consumidor exportado no ejecuta grafos.
- Instancias de escena y claves de `extension_data` distintas de
  `animation_clips`: aviso con el detalle.
- Todo lo demás sigue como en TASK-61 (componentes desconocidos,
  `exports_to_bevy = false`, campos `ComponentRef`/`Enum` degradados,
  padres huérfanos).
