# Atlas de prueba de LUMI — registro del recurso

Recurso propio generado **fuera** de Bevy 2D Editor con Python 3.8 o
superior (`generar.py`, solo biblioteca estándar, sin dependencias
externas). El editor no genera estas imágenes: las importa, las
muestra y persiste la referencia. Esta distinción se mantiene en toda
la evidencia de TASK-556.

## Receta registrada (`receta.json`, versión 1)

| Campo | Valor |
|---|---|
| `version` | 1 |
| `seed` | 4201 (la variante de control usa 4202) |
| `celda` | 32 × 32 px |
| `columnas` × `filas` | 8 × 1 (PNG 256 × 32 RGBA) |
| `orden` | reposo, paso, salto, semilla, enemigo, tierra, puerta, plataforma |
| `sha256_rgba` (4201) | `0a7c9bc50e80232f19f3b2535feba5dac799990ac006cdc51e7e2f0112670306` |
| `sha256_png` (4201, entorno productor) | `3918f59eccd0ba5efac78b13f072d9fd49b954939a10f245209d2895c53ff336` |

La semilla cambia únicamente la textura de la tierra (índice 5); las
otras siete celdas se conservan. La semilla gráfica es independiente
del generador de nivel. `sha256_rgba` (píxeles sin comprimir, orden
por filas) es la identidad canónica: el contenedor PNG depende de la
versión de zlib y su hash puede variar entre entornos sin que cambie
ningún píxel (verificado en TASK-556: misma semilla, mismo RGBA,
distinto `sha256_png` con otro zlib).

## Licencia y procedencia

- Autoría propia/original, declarada por el propio material
  («Recurso original generado fuera de Bevy 2D Editor … sin
  dependencias externas»). No contiene recursos de terceros.
- El material original no nombra una licencia distinta; al residir en
  este repositorio queda bajo su licencia dual MIT OR Apache-2.0
  (`LICENSE-MIT` / `LICENSE-APACHE` en la raíz). No se le atribuye
  ninguna otra licencia.

## Regeneración reproducible

```sh
python3 generar.py --seed 4201 --out ensayo   # dos veces: RGBA idéntico
python3 generar.py --seed 4202 --out variante # solo cambia la celda 5 (tierra)
```

Verificación TASK-556 (esta máquina): 4201 ×2 idénticos en RGBA y en
PNG; 4202 difiere en 440 píxeles, todos dentro de la celda 5.

## Importación como lo haría un artista

- **GUI**: crear/seleccionar la entidad, componente `editor.Sprite2D`,
  botón «Import image…» del campo de imagen del Inspector
  (`sprite-asset-import-input`). El protagonista se encuadra sin
  dividir el fichero: clip de animación regular (celda 32 × 32,
  8 columnas) cuyo primer fotograma es la celda `reposo`.
- **CLI/Rust** (TASK-629): `editor-scene-cli asset-import`; the
  retired TS SDK import check (`check-sdk-import.mjs`) is ported in
  `examples/rust-consumer/tests/lumi_rs03.rs`.
- **Reemplazo**: reimportar otro fichero con el mismo nombre
  (`lumi.png`, p. ej. la variante 4202) conserva las referencias de la
  escena; solo cambian los píxeles de la celda sustituida. Dividir el
  atlas en ficheros solo haría falta para sustituir celdas por
  separado o aplicar perfiles por celda.
- **Cancelación**: Escape en el campo de nombre revierte la edición
  sin confirmar; un PNG corrupto se rechaza antes de registrar nada
  (error visible, recurso anterior intacto).

Prueba: `frontend/tests/task556-lumi-import.spec.ts` (config
`frontend/playwright.task556.config.ts`, puerto 53166).
