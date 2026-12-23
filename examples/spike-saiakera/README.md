# TASK-186 spike — Bevy2D → Saiakera (desechable)

Ejemplo mínimo y reproducible del spike de interoperabilidad con Saiakera.
No es código de producción: ningún crate depende de esto y Bevy2D no
requiere Saiakera para compilar ni funcionar.

## Qué hace

Convierte las 4 instancias colocadas de la escena real
`examples/platformer-minimal/scenes/main.scene.json` (SceneDocument v0.1)
a un documento Saiakera *modules Assembly* v1, y lo mide con el binario
local de Saiakera. El veredicto y el mapa de pérdidas están en
[`docs/spikes/task186-saiakera-interoperability.md`](../../docs/spikes/task186-saiakera-interoperability.md).

## Reejecutar (acotado, sin red)

```bash
python3 examples/spike-saiakera/convert.py
# saiakera no está en PATH en esta máquina; ruta al binario local existente:
timeout 15 /var/mnt/DiscoAgentic/Proyectos/10-rust/Saiakera/saiakera/target/release/saiakera \
  modules examples/spike-saiakera/bevy-platformer.modules.json
```

Esperado: exit `0`, JSON con `"schema": "saiakera.modulos.v1"`,
`counts.instances = 4` y `measurement.passed = true`
(sujeto `inst_player_main`, 400/400 px visibles). La salida es
determinista: dos pasadas consecutivas producen bytes idénticos.

## Ficheros

- `convert.py` — conversor stdlib desechable (este spike).
- `bevy-platformer.modules.json` — artefacto Saiakera generado y versionado
  como evidencia; se regenera con el comando de arriba.
