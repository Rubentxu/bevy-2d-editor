---
id: TASK-57
title: Mostrar la imagen real de Sprite2D.asset en preview
status: Done
assignee: []
created_date: '2026-12-12T23:25:53Z'
updated_date: '2026-12-25T09:19:07Z'
labels:
  - area:rust
  - clase:feature
  - oleada:legacy
  - sin-hito
dependencies:
  - TASK-56
type: feature
ordinal: 57000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: un Sprite2D asignado a un recurso importado muestra su PNG real en edicion y en Play, tanto en entidades directas como instanciadas. Hoy las proyecciones construyen sprites de color sin resolver Sprite2D.asset (preview_runtime.rs spawn_entity/spawn_preview_entity); esta tarea conecta la referencia editorial con el Image de Bevy reutilizando el almacen existente, sin otro catalogo ni otra infraestructura de importacion. El ID de archivo sigue equivaliendo a su path. Depende de B20-01. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-02.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Un PNG no cuadrado con transparencia asignado a Sprite2D.asset se ve en edicion y en Play, en entidad directa e instanciada, compartiendo la misma regla de resolucion. *(Verificado: PNG 200x100 sembrado — muestras identicas en directa e instanciada, edicion y Play (rojo 9900px, azul 19800px coherentes con el PNG); ambas proyecciones por el helper unico build_sprite_from_values.)*
- [x] #2 La resolucion reutiliza el almacen de recursos existente (AssetReference/bytes); la referencia editorial de la escena no cambia. *(Verificado: bytes desde ProjectStore resources/<id> (mirror que escribe import_asset_file) -> Image::from_buffer -> Handle compartido cacheado; sin catalogo ni importador nuevos; formato intacto.)*
- [x] #3 Un asset ausente produce diagnostico visible o fallback declarado, nunca un crash ni un sprite de color silencioso como si fuera la imagen. *(Verificado: diagnostico exacto entry-not-found via get_sprite_image_diagnostics + warn con entidad; fallback magenta declarado (7722px medidos); cero errores de pagina.)*
- [x] #4 Guardar y recargar conserva la referencia y la imagen mostrada. *(Verificado: save + reload de pagina + load conservan asset y muestras, incluido el alfa sobre el color de borrado.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-57)**: resolucion sincronica bytes->Image con cache por asset (SpriteImageCache), diagnosticos drenables e invalidacion hot-reload.
- **Evidencia**: spec task57 4 escenarios verdes con sonda de pixeles en canvas decodificado; Rust editor-bevy --lib 388 + hot_reload 4 (7 nuevos); tsc/eslint/prettier verdes; CI 13/13 en PR #255 (gate dedicado nuevo). Integracion requirio declarar 3 globals nuevos en el inventario archcheck y reescribir 2 comentarios historicos que un test de fitness detectaba como declaracion (falso positivo documentado en el commit).
- **Residuales**: solo PNG decodifica en preview (JPEG/WebP/GIF -> diagnostico + fallback declarado; ampliar features es trivial si se decide); invalidacion tras reimport depende de eventos hot-reload; asset-thumbnails T3/T4 preexistentes fallan por escribir OPFS crudo sin rehidratar (no causado por este cambio).
- **Merge**: PR #255 squash `714783c` en `origin/main`; CI 13/13 pass.
