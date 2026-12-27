# Repetir una edición de LUMI por SDK, MCP y Code Mode (TASK-560 / LUMI-06)

Una misma edición sobre la escena de TASK-558
(`examples/lumi/sdk/project/scenes/el-despertar.scene.json`),
aplicada por tres rutas sobre **copias temporales byte-idénticas**
(sha256 `f6fb7f778879…` antes de editar; el artefacto versionado
no se tocó). Reproducible con:

```sh
bld rust cargo build -p editor-bevy --bin editor-sdk-server \
  --bin editor-mcp-server --bin editor-scene-cli --bin play-scene
bld rust cargo build -p editor-application --bin editor-code-mode
node examples/lumi/compare-560.mjs            # SDK + MCP + sonda fail-closed
# Con proveedor OpenSandbox real (docs/code-mode-opensandbox.md):
EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:18189 \
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=<clave env> \
  node examples/lumi/compare-560.mjs          # las tres rutas
```

## Edición elegida y por qué es comparable

`semilla_3` · `editor.Transform2D.translation.x` · **120 → 160**
(x positivo: ver sonda de negativos abajo). Es UNA operación
`component.set_field` con guarda `expectedRevision` en las tres
rutas; reversible (mismo op al revés); y con efecto observable en
partida: la semilla queda en (160, 40), sobre la trayectoria tras
el salto de la ruta ganadora de TASK-558, así que el nivel sigue
siendo ganable y la puntuación 3/3 lo confirma. Las tres rutas
terminan en el **mismo fichero byte a byte**:

```text
edited sha256 (las 3 rutas): c0406d324b50c8a456668b407206776631abe3f397646c5c126dc15e695453df
revision0 (las 3):           f6fb7f7788791d367b5bd46c52717bfb42d60d87b066d9518452b273737cd9a9
```

## Resultado por ruta (ejecución literal, proveedor real en Code Mode)

Secuencia por ruta: descubrimiento → `scene.get` (revisión) →
sonda negativo → `entity.get` antes → `component.set_field` →
sonda revisión obsoleta → `entity.get` después. Después, fuera de
la ruta, `play-scene` con la ruta ganadora de TASK-558 sobre cada
copia editada.

| Ruta | Ops | Bytes medidos | Duración | Efecto / revisión |
|---|---|---|---|---|
| SDK persistente | 7 | 67 771 (JSON recibido por el cliente) | 84 ms pared ops | x=160; rev `c0406d32…`; win 3/3 tick 31 |
| MCP (stdio) | 7 tools/call | 68 686 (`mcpStats.payloadBytes`) | 94 ms pared ops | x=160; rev `c0406d32…`; win 3/3 tick 31 |
| Code Mode (OpenSandbox) | 7 internas | 4 043 bridge req+resp | 5 513 ms binario (701 ms dentro) | x=160; rev `c0406d32…`; win 3/3 tick 31 |

Salidas literales decisivas:

```text
TASK560[sdk.negative_probe] {"ok":false,"kind":"usage"}
TASK560[mcp.negative_probe] {"ok":false,"kind":"invalid_input"}
TASK560[codemode.summary] {"route":"codemode","status":"PASS","wallMs":5513,"exit":0,"outcome":"completed","mcp_calls":7,"payload_bytes":4043,"tools_used":["discover","scene.get","component.set_field","entity.get"]}
TASK560CM[discover.component.set_field] {"found":true,"effect":"external-write","required_permission":"project.external-write","mcp_tool":null}
TASK560CM[stale_revision_probe] {"refused":true,"code":"revision_conflict","message":"stored scene scenes/el-despertar.scene.json has moved on; refusing to overwrite"}
RESULT outcome=win score=3/3 ticks=31 player=(300,40)  (exit 0, las tres copias)
TASK560 COMPARE PASS
```

Sin proveedor, Code Mode no ejecuta nada (fail-closed verificado):

```text
{"route":"codemode","status":"NOT_RUN","cause":"provider_unavailable","probeExit":9,"probeWallMs":4}
```

## Descubrimiento (AC1, sin fijar ningún total global)

- SDK: `capabilities` → 114 entradas, 65 321 bytes JSON, 50 ms.
- MCP crudo: `initialize` + `tools/list` → 78 herramientas,
  273 bytes enviados / 40 467 recibidos; presentes `scene.get`,
  `entity.get`, `component.set_field`, `discover`, `describe`.
- Code Mode: `discover` con `query:"component.set_field"` dentro
  del sandbox → pasaporte `effect:"external-write"`,
  `required_permission:"project.external-write"` (la operación es
  `editor-cli.component.set_field`; el filtro por `api` debe
  ser `editor-cli`, no `editor-mcp` — primer intento falló así y
  quedó registrado en la ejecución).

## Revisión obsoleta (AC2)

En las tres rutas la segunda escritura con la revisión previa a
la edición fue rechazada (`revision_conflict`) y la lectura
posterior conserva x=160: la sonda no sobrescribió nada.

## Diferencias de coste y sus causas

- **Muro**: SDK ≈ MCP (84/94 ms; mismo núcleo de despacho, el
  sobre JSON-RPC de MCP no se nota en 7 ops). Code Mode es ~60×
  el pared del SDK (5,5 s) aunque el programa interior tarda
  701 ms: el coste es el ciclo de vida del sandbox (crear,
  subir programa+shim, puente de ficheros, destruir), no la
  edición. Es el precio del aislamiento real.
- **Bytes**: el descubrimiento domina en SDK/MCP — el inventario
  `capabilities` completo (65 KB) se paga entero aunque solo se
  necesite una operación. Code Mode consultó solo el pasaporte
  buscado y compuso las 7 llamadas dentro del sandbox: 4 043
  bytes bridge en total, ~17× menos que el payload MCP. Sin la
  op de descubrimiento, la edición pura son ~2,1 KB en SDK/MCP.
- **Tokens**: NOT_RUN en las tres rutas. No hay LLM en el bucle
  ni contador real; no se inventa ninguno (proxy declarado en
  TASK-195: bytes, nunca tokens).
- **Permisos**: `component.set_field` es `external-write`; en
  Code Mode la lista por defecto lo excluye y hubo que nombrarlo
  con `--allow-tool` (opt-in explícito, TASK-305). En MCP stdio
  la autorización es la confinación `--project-dir` al arrancar.

## Donde una ruta no puede (sonda de negativos, AC2 ampliada)

Mover `semilla_1` a x=−120 con `component.set_field` **falla en
las tres rutas** con el mismo mensaje de argv
(`error: unexpected argument '-1' found`), aunque con distinto
código: SDK `kind:"usage"` (exit 2), MCP y Code Mode
`code:"invalid_input"` (exit 5). Causa: el despacho compartido
reconstruye argv `--value -120` y el parser lo toma por flag —
es el hueco H5 de TASK-558, vivo en el núcleo compartido, no en
los transportes. Divergencia observada: el binario directo
`editor-scene-cli component-set-field … --value -120` SÍ aceptó
el valor en sonda previa (exit 0, `old_value:-160`); el rechazo
es del despacho en proceso (persistente/MCP→CLI), no del binario.
Por eso la edición comparable usa un destino positivo.

## No verificado

- Tokens de ningún agente/LLM real ejecutando estos clientes
  (NOT_RUN declarado; haría falta un contador real por ruta).
- Code Mode con bundle SDK (`--bundle-dir`, TASK-195): aquí el
  programa usa el `mcp` inyectado vía `mcp.call`, no el SDK
  empaquetado dentro del sandbox.
- WebMCP en navegador y GUI: fuera de alcance (otra tarea corre
  en GUI en paralelo); la partida se verificó con `play-scene`.
- Persistencia tras reabrir en GUI del proyecto CLI (H10 de
  TASK-558): sin cambios aquí.
