# TASK-186 — Spike de interoperabilidad Saiakera

- **Fecha**: 2026-12-23. **Rama**: `main` (base `a30c795`).
- **Naturaleza**: spike acotado (propuesta A16). No es una feature ni una
  integración. Ningún crate cambia; cero dependencia nueva.
- **Pregunta**: ¿puede intercambiarse una escena/animación entre Bevy2D y
  un formato existente de Saiakera, en un sentido, con artefactos reales?

## Veredicto: viable condicionado como sonda unidireccional; no integrar

1. **SÍ hay intercambio real en un sentido**: la escena colocada de
   `platformer-minimal` (SceneDocument v0.1) se convierte a un documento
   Saiakera *modules Assembly* v1 y el binario local de Saiakera lo
   acepta, lo mide y emite veredicto (`measurement.passed = true`),
   de forma determinista. Ejemplo reproducible en
   [`examples/spike-saiakera/`](../../examples/spike-saiakera/README.md).
2. **NO es un intercambio de escena sin pérdidas**: solo sobrevive el
   layout (identidad de instancia + caja en el plano). Componentes,
   sprites, clips, jerarquía semántica y overrides se pierden (tabla
   abajo). Saiakera modules describe geometría para ensayo
   cinematográfico; Bevy2D describe entidades jugables. Son modelos
   distintos, no dos serializaciones de lo mismo.
3. **Recomendación**: no construir integración de producción ahora.
   Valor realista: previsualización/bloqueo de layout 2D en Saiakera
   (¿qué se ve y qué se oculta desde una cámara?) sin tocar el editor.
   Reevaluar solo si ese caso de uso se adopta explícitamente.

## Qué es Saiakera aquí (verificado, no asumido)

Saiakera es un proyecto Rust independiente de dirección de planos
cinematográficos con agentes («shot direction»), con CLI propia y
schema JSON v1 por familia de artefactos. En esta máquina:

- Repo local: `/var/mnt/DiscoAgentic/Proyectos/10-rust/Saiakera/saiakera`
  (HEAD `6b7a308` al ejecutar el spike). Sin binario en PATH
  (`command -v saiakera` vacío); se invocó el binario ya construido en
  `target/release/saiakera`. También existe un tarball local
  `saiakera-linux-x86_64.tar.gz` en ese repo. Nada se instaló ni se
  descargó.
- `saiakera version --json` → `0.1.0`, build revision
  `e566ef2aef73eb0702f9d3d90722e53795f1a6d4`, schema
  `saiakera.version.v1`. Sin release publicada (el propio README dice
  «No GitHub Release is published yet»).
- `saiakera doctor --json` → pass en binario/ffmpeg/ffprobe;
  `mcp_configuration` con `feature_enabled: false` en este binario:
  el surface MCP queda **NOT_RUN** (no se probó).
- Formatos de intercambio descubiertos por `capabilities --json`/`--help`
  y ejemplos del repo: *Puerto Brief* (planner de un plano fijo:
  `shot`, `camera_end_cm`, umbrales de visibilidad), *modules Assembly*
  v1 (`version/name/road/camera/subject/instances[]` con
  `form/size|radius/position/parent`), *Film*, proyecto/composición
  *cinematic*, ensayo (*rehearsal*) y sujeto GLB. El más cercano a una
  escena general es **modules Assembly**; por eso es el elegido.
- Precedente Bevy2D sin reabrir: TASK-37 (Done) fijó que BSN es formato
  propio del editor con roundtrip verificado y pérdidas documentadas;
  este spike no lo toca ni lo extiende.

## Intercambio probado (un sentido: Bevy2D → Saiakera)

Entrada real: `examples/platformer-minimal/scenes/main.scene.json`
(4 instancias con `editor.Transform2D`: player, enemy, ground, pickup).
Conversor desechable stdlib:
[`examples/spike-saiakera/convert.py`](../../examples/spike-saiakera/convert.py)
→ [`bevy-platformer.modules.json`](../../examples/spike-saiakera/bevy-platformer.modules.json).
Validación real: `saiakera modules <generado>` sobre ese artefacto.

| Campo Bevy2D (SceneDocument v0.1) | Destino Saiakera modules v1 | Resultado |
|---|---|---|
| `instances{}` (id, asset_ref) | `instances[].id` | **Se conserva** la identidad de instancia (4/4) |
| `Transform2D.translation` (px) | `position` [x,y,0] m (px/100) | **Se conserva** el layout en el plano XY; unidades inventadas por el spike (100 px = 1 m); Y de Bevy pasa a altura Y de Saiakera |
| `Transform2D.scale` (px) | `size` [sx,sy,0.6] m | **Parcial**: ground 800×40 px → 8×0.5 m (con suelo de 0.5 m); instancias unitarias reciben huella mínima inventada de 0.5 m (la escala de instancia no es el tamaño del sprite) |
| `Transform2D.rotation` | — | **Se pierde** (0 en el ejemplo; modules no tiene rotación por instancia en este uso) |
| `entities[]`, `parent`, jerarquía | `parent` (sin uso en la conversión) | **Se pierde**: el ejemplo usa `instances`, no entidades; nada mapea semántica de padre editor |
| Componentes (`editor.Sprite2D`, `game.PlayerController`, …) y sus `values` | — | **Se pierde todo**: modules no tiene componentes; color/ancla/asset no existen allí |
| Overrides de instancia (`game.EnemyPatrol.speed = 80`) | — | **Se pierde** |
| `animation_clips` (atlas, frames, `frame_duration_ms`, `loop`, markers) | — | **Se pierde**: modules Assembly estático no representa clips atlas; un clip Saiakera vive en rig/motion_track de escenas articuladas, otro modelo |
| `scene_id`, `name`, `version` | `name` del documento | **Sustituido**: el spike declara nombre/cámara/road/subject; Saiakera no tiene `scene_id` |
| Cámara, road | `camera{eye,target,fov_deg,up}`, `road{x_limits,z_limits}`, `subject` | **Inventados por el spike** (cámara frontal al plano z=0); Bevy2D no los tiene |

Lectura honesta: lo conservado es «qué cajas hay y dónde, en 2D».
Todo lo que hace jugable/editorial a la escena queda fuera. El sentido
inverso (Saiakera → SceneDocument) no se probó: exigiría un importador
nuevo y heredaría las mismas pérdidas en espejo.

## Evidencia primaria

| Comprobación | Comando exacto | Resultado |
|---|---|---|
| Descubrimiento CLI | `command -v saiakera` | vacío (no en PATH); binario local usado por ruta absoluta |
| Versión Saiakera | `saiakera version --json` (binario local) | **PASS** — 0.1.0, build `e566ef2…`, exit 0 |
| Capacidades/formatos | `saiakera capabilities --json` | **PASS** — modules/cinematic/film/etc. anunciados |
| Doctor | `saiakera doctor --json` | **PASS** con límite: MCP `feature_enabled: false` → MCP **NOT_RUN** |
| Control sobre artefacto propio Saiakera | `saiakera modules …/examples/modulos.json` | **PASS** — exit 0, counts 6 instancias (control de que el binario mide) |
| Conversión Bevy→Saiakera | `python3 examples/spike-saiakera/convert.py` | **PASS** — 4 instancias desde la escena real |
| Intercambio real | `timeout 15 saiakera modules examples/spike-saiakera/bevy-platformer.modules.json` | **PASS** — exit 0, `schema saiakera.modulos.v1`, `counts.instances=4`, `measurement.passed=true` (sujeto `inst_player_main` 400/400 px, occluded 0), `exit_passed=true` |
| Determinismo | segunda pasada + `diff` contra la primera | **PASS** — salida byte-idéntica |
| Tests Rust del workspace | — | **NOT_RUN** justificado: el spike no añade ni toca código Rust (solo `docs/` + `examples/spike-saiakera/`); no hay nada que compilar |
| Sentido inverso Saiakera→Bevy | — | **NOT_RUN** fuera de alcance (un sentido basta para AC) |

AC1 (ejemplo reproducible o decisión negativa; sin dependencia
obligatoria): **PASS** — ejemplo reproducible arriba; `git status` del
commit solo muestra `docs/spikes/` y `examples/spike-saiakera/`.
AC2 (evidencia primaria con comando/PASS/FAIL/NOT_RUN y límites):
**PASS** — esta tabla; límites en la sección siguiente.

## Coste estimado de una integración real (si se adoptara)

- **Unidireccional robusto Bevy→Saiakera** (layout + cámara derivadas
  con criterio, tamaños de sprite reales desde scene-assets, tests con
  el binario en ambos repos): ~1–2 semanas-persona. Seguiría siendo
  lossy por diseño (sin componentes ni clips).
- **Bidireccional sin pérdidas: inviable sin extender formatos** en
  alguno de los dos lados (modules no tiene componentes/clips;
  SceneDocument no tiene cámara/road/fov). Forzar un superset común
  es el «framework prematuro» que la ficha prohíbe: meses y un
  segundo formato que mantener en dos proyectos.
- **Riesgo de formato**: Saiakera va por 0.1.0 sin release; sus schemas
  v1 son locales y su CLI cambia rápido (revisiones de build sin
  publicar entre HEAD de repo y binario). Toda integración arrastraría
  ese movimiento.

## Límites y riesgos

- Una sola escena, un sentido, cuatro cajas: prueba de viabilidad del
  punto más simple (layout), no de equivalencia de escenas.
- Unidades (px→m), huella mínima, cámara, road y subject son decisiones
  del spike, no semántica compartida; otro conversor podría medir otro
  resultado legítimamente.
- `measurement.passed` de Saiakera es evidencia técnica de visibilidad
  de esa escena, no aprobación de dirección ni de paridad con Bevy.
- El binario probado es un build local no publicado; otro build puede
  diferir (MCP, features). Reejecutar exige ese artefacto local o un
  `cargo install` autorizado en la máquina destino.
- Sin procesos persistentes ni red: solo `convert.py` (stdlib) y el
  binario local con `timeout`.
