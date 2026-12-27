# Code Mode con OpenSandbox efectivo (TASK-189)

`editor-code-mode` ejecuta programas JS **no confiables dentro de un
sandbox OpenSandbox** (Docker runtime + execd), nunca en el host.
Sin proveedor configurado o alcanzable, la ejecución se rechaza
(`outcome: "provider_unavailable"`, exit 9) y no se ejecuta nada:
no existe fallback en el host.

Este documento describe el despliegue **local, loopback-only y sin
descargas de red** verificado en esta máquina el 2026-12-23, usando
solo artefactos ya presentes. Si un paso exigiera red, es señal de
bloqueo: no se ejecuta.

## Piezas presentes en esta máquina (sin descargas)

```sh
docker images --format '{{.Repository}}:{{.Tag}}' | grep -i sandbox
# opensandbox/execd:release-1.3.0
# opensandbox/egress:release-1.3.0
# node:latest                      (imagen del sandbox de programa)

ls ~/.cache/uv/archive-v0/*/bin/opensandbox-server
# Entornos `uv tool` ya creados con opensandbox-server 1.3.1
# (fastapi/uvicorn/docker-py incluidos). En el momento de escribir
# esto: archive-v0/szbMtQG8oK1n6d9c/bin/opensandbox-server
# y archive-v0/YyvnQC8KcZJJkgec/bin/opensandbox-server.
# Si cambia el hash, usa el que liste el `ls` anterior.
```

El servidor extrae el binario `execd` de su imagen y lo inyecta en
la imagen del sandbox (`node:latest`): por eso el programa puede
ser Node aunque la imagen `execd` no lo traiga. La imagen del
sandbox debe existir ya en local; si no existe, Docker intentaría
descargarla (red) — no hacerlo en este despliegue.

## Configuración del servidor (loopback)

```toml
# sandbox.toml — ejemplo verificado
[server]
host = "127.0.0.1"
port = 18089
api_key = "task189-local-probe-key"   # clave sintética local; fuera del sandbox siempre
max_sandbox_timeout_seconds = 3600

[log]
level = "INFO"

[runtime]
type = "docker"
execd_image = "opensandbox/execd:release-1.3.0"

[storage]
allowed_host_paths = []

[store]
type = "sqlite"
path = "/tmp/task189-probe/opensandbox.db"

[docker]
network_mode = "bridge"
port_range_min = 45000
port_range_max = 45100
publish_host = "127.0.0.1"
drop_capabilities = ["AUDIT_WRITE", "MKNOD", "NET_ADMIN", "NET_RAW", "SYS_ADMIN", "SYS_MODULE", "SYS_PTRACE", "SYS_TIME", "SYS_TTY_CONFIG"]
no_new_privileges = true
pids_limit = 256

[ingress]
mode = "direct"

[egress]
image = "opensandbox/egress:release-1.3.0"
mode = "dns"
readiness_timeout_seconds = 30.0

[renew_intent]
enabled = false
```

Notas:

- Puerto `18089`: verificado libre en esta máquina. El `18080` lo
  ocupaba un proceso ajeno y el `18099` aloja **otro** servidor
  OpenSandbox preexistente (no creado por este procedimiento; no
  tocarlo). Comprueba con `ss -ltn` antes de elegir puerto.
- `publish_host = "127.0.0.1"`: los puertos de execd de cada
  sandbox solo se publican en loopback.
- Rango `45000-45100`: cada sandbox consume 2-3 puertos; que no
  colisione con otros rangos en uso en la máquina.

## Arranque, verificación y parada

```sh
mkdir -p /tmp/task189-probe
# Guardar el sandbox.toml anterior en /tmp/task189-probe/sandbox.toml
# (ajustar la ruta del sqlite).

SERVER_BIN=$HOME/.cache/uv/archive-v0/szbMtQG8oK1n6d9c/bin/opensandbox-server
setsid -f sh -c 'echo $$ > /tmp/task189-probe/server.pid; exec '"$SERVER_BIN"' --config /tmp/task189-probe/sandbox.toml' \
  </dev/null >>/tmp/task189-probe/server.log 2>&1

curl -s http://127.0.0.1:18089/health
# {"status":"healthy"}
curl -s -H 'OPEN-SANDBOX-API-KEY: task189-local-probe-key' http://127.0.0.1:18089/version
# {"version":"1.3.1"}
```

Parada (solo si arrancaste el servidor; mata su grupo completo):

```sh
kill -- -$(cat /tmp/task189-probe/server.pid)
ss -ltn | grep 18089   # debe quedar libre
```

Residuos propios a revisar al terminar: el servidor crea un
contenedor caché de `execd` (`sandbox-execd-<uuid>`) mientras vive,
y cada sandbox crea su contenedor. Tras parar el servidor, lista
solo lo tuyo y retíralo:

```sh
docker ps -a --filter ancestor=opensandbox/execd:release-1.3.0
docker ps -a --filter ancestor=node:latest --format '{{.Names}} {{.CreatedAt}}'
# Borrar únicamente los contenedores creados durante tu sesión.
# Jamás tocar contenedores ajenos (en esta máquina hay otros).
```

Los sandboxes creados por `editor-code-mode` se autodestruyen al
terminar cada ejecución (`DELETE /sandboxes/{id}` en todos los
caminos); verifícalo con
`curl -s -H 'OPEN-SANDBOX-API-KEY: ...' http://127.0.0.1:18089/sandboxes`
(items vacío tras las pruebas).

## Uso desde `editor-code-mode`

Por variables de entorno (la credencial nunca entra al sandbox):

```sh
EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:18089 \
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=task189-local-probe-key \
editor-code-mode --project-dir <dir> --program program.js
```

o por flag `--opensandbox-url` (la clave no tiene flag: desde
TASK-330 solo entra por `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`;
pasar el antiguo flag de clave hace fallar el binario al
instante remitiendo a esa variable).
Opcionales: `--opensandbox-image` (def. `node:latest`),
`--sandbox-cpu` (def. `500m`), `--sandbox-memory` (def. `512Mi`).
Presupuestos del dominio intactos: `--timeout-ms`, `--max-calls`,
`--max-output-bytes`, `--allow-tool`.

Sin URL configurada, o con el servidor caído, la salida es
`provider_unavailable` (exit 9) sin ejecutar nada — probado por
los tests siempre-activos `fail_closed_*` de
`crates/editor-application/tests/code_mode.rs`.

## Tests del proveedor real

```sh
# Siempre (gate fail-closed, sin servidor):
bld rust cargo test -p editor-application --test code_mode

# Proveedor real (servidor levantado según arriba):
bld rust cargo test -p editor-application --test code_mode -- --ignored
```

URLs/clave de test sobrescribibles con
`TASK189_TEST_OPENSANDBOX_URL` / `TASK189_TEST_OPENSANDBOX_API_KEY`.
Cada test crea su sandbox con límites declarados y verifica su
borrado; sin servidor, no ejecutar la variante `--ignored` a
ciegas (fallaría por conexión, no por el código).

## Carril TASK-333: los 16 tests en una orden

El stage `opensandbox-provider-tests` de
`pipelines/gates/contracts.pipeline.kts` solo ejecuta estos tests
si el llamante exporta `TASK189_TEST_OPENSANDBOX_URL`. Sin URL,
el gate **no** cuenta un verde silencioso (TASK-333): el stage
imprime `NOT_RUN`, sale 0 para no bloquear el desarrollo local, y
el recibo `target/pipeline-receipts/contracts.json` registra la
marca en `notRun[]` (`status: "NOT_RUN"`, `testsExecuted: 0`,
`testsNotRun: 16`) en vez de en `checks[]`; el resumen del
pipeline imprime `SUMMARY contracts:
opensandbox-provider-tests=NOT_RUN ...`. El inventario
(`node tools/pipeline-inventory/inventory.mjs`) separa a partir
de ese recibo los tests *cableados* (16, con `--ignored` en el
pipeline) de los *ejecutados en el último gate* (0 sin URL).

El carril versionado que sí los ejecuta — pensado como manual o
nocturno — levanta el servidor local y corre los 16 de una orden:

```sh
scripts/opensandbox-provider-tests.sh
```

El script (sin descargas ni instalación) descubre el binario
`opensandbox-server` ya instalado en
`~/.cache/uv/archive-v0/*/bin/` (o `OPENSANDBOX_SERVER_BIN`),
exige las imágenes locales `opensandbox/execd:release-1.3.0`,
`opensandbox/egress:release-1.3.0` y `node:latest`, elige el
primer puerto libre desde `OPENSANDBOX_TEST_PORT` (def. 18089),
escribe un `sandbox.toml` loopback en un workdir temporal,
arranca el servidor, aplica el prelude ALSA y el freshen de
binarios hermanos de TASK-326, ejecuta `generators --ignored`
(5) y `code_mode --ignored` (11), para el servidor y retira solo
los contenedores creados en esa ejecución. Deja evidencia JSON
en `target/pipeline-receipts/opensandbox-provider-last-run.json`
(versión del servidor, conteos por suite, wall time, HEAD;
sobrescribible con `OPENSANDBOX_EVIDENCE_OUT`). Salidas: 0 =
16/16, 1 = alguna suite falló, 2 = prerrequisito ausente (el
motivo exacto se imprime).

Ejecución medida en esta máquina (2026-12-25, sobre HEAD
`9754bf5` con los cambios de pipeline de TASK-333 sin commitear —
ningún cambio Rust; registro completo en
`docs/testing/opensandbox-provider-last-run.json`):

| Suite | Ejecutados | Pasados | Fallados | libtest |
|---|---|---|---|---|
| generators (`-- --ignored`) | 5 | 5 | 0 | 18.87 s |
| code_mode (`-- --ignored`, bundle SDK incluido) | 11 | 11 | 0 | 13.04 s |
| **Total** | **16** | **16** | **0** | **36.395 s (ambas suites)** |

Servidor: `opensandbox-server` 1.3.1
(`~/.cache/uv/archive-v0/szbMtQG8oK1n6d9c/bin/opensandbox-server`)
en `http://127.0.0.1:18089`; al terminar, puerto libre y sin
contenedores residuales de la ejecución.

## Garantías medidas en esta máquina (2026-12-23)

- Ejecución real dentro del sandbox: el programa compone 6
  operaciones MCP y valida la escena (fixture TASK-177) con el
  store en el host.
- Aislamiento de datos: variable centinela del host y clave del
  proveedor ausentes del entorno del programa.
- Red: política `deny`-all; la resolución DNS dentro del sandbox
  falló (`curl`: exit 6) en la sonda; el test de egress usa
  `fetch` a un destino sintético y exige bloqueo.
- Límites: `memory.max`/`cpu.max` de cgroup leídos desde dentro
  del sandbox (512Mi / 500m por defecto).
- Cancelación: presupuestos de timeout/output/llamadas
  interrumpen el comando en execd; el sandbox desaparece del
  plano de control tras cada prueba.
- Limpieza: `GET /sandboxes` vacío tras las ejecuciones; el
  servidor de control se para al terminar la tarea.

## TASK-195: mismo programa SDK fuera y dentro (bundle --bundle-dir) — histórico, sustituido por TASK-625

> TASK-625 retiró este recorrido: ya no se compila ni se sube
> ningún bundle SDK TypeScript, el test
> `sdk_bundle_program_runs_inside_sandbox` no existe, y el script
> de la lane y el pipeline ya no conocen `TASK195_SDK_BUNDLE_DIR`.
> La sección siguiente es el registro histórico de la medición;
> el recorrido normal vigente es el plan de datos Rust de la
> siguiente sección.

Desde TASK-195 la allowlist por defecto de Code Mode y las tools
del MCP se derivan del catálogo de pasaportes (B01): no hay lista
manual que pueda divergir. Un programa TypeScript del SDK
compilado (`frontend/src/sdk`, incluido
`mcp-codemode-roundtrip.ts`) se ejecuta con el mismo código
fuente (a) fuera, vía el transporte MCP directo del SDK
(`createNodeMcpTransport`, contra `editor-mcp-server`), y
(b) dentro del sandbox, vía el puente de ficheros, pasando
`--bundle-dir <dir-compilado>` a `editor-code-mode`: el runner
sube los `.js`/`.mjs`/`.json` del directorio a `/work/bundle/`
y arranca el programa desde ahí; el shim inyecta `globalThis.mcp`
y el programa selecciona el transporte puente
(`createBridgeMcpTransport`) en vez del directo.

```sh
# Compilar el SDK a un directorio bundle
OUT=$(mktemp -d)
frontend/node_modules/.bin/tsc -p frontend/src/sdk/tsconfig.json \
  --noEmit false --outDir "$OUT" --rootDir frontend/src/sdk
printf '{"type":"module"}\n' > "$OUT/package.json"

# Fuera (MCP directo):
EDITOR_MCP_SERVER=$PWD/target/debug/editor-mcp-server \
EDITOR_PROJECT_DIR=/tmp/proj node "$OUT/mcp-codemode-roundtrip.js"

# Dentro (OpenSandbox, servidor según la sección anterior):
EDITOR_CODEMODE_OPENSANDBOX_URL=http://127.0.0.1:18195 \
EDITOR_CODEMODE_OPENSANDBOX_API_KEY=task195-local-probe-key \
editor-code-mode --project-dir /tmp/proj2 \
  --program "$OUT/mcp-codemode-roundtrip.js" --bundle-dir "$OUT"

# Test ignorado equivalente (con el servidor levantado):
TASK195_SDK_BUNDLE_DIR=$OUT TASK189_TEST_OPENSANDBOX_URL=http://127.0.0.1:18195 \
TASK189_TEST_OPENSANDBOX_API_KEY=task195-local-probe-key \
bld rust cargo test -p editor-application --test code_mode \
  sdk_bundle_program_runs_inside_sandbox -- --ignored
```

Medición (2026-12-23, esta máquina): el mismo programa hace 12
llamadas tools/call en ambos modos; fuera, 5360 bytes de payload
JSON de tool y ~44 ms de programa; dentro, los mismos 5360 bytes
de payload de tool (método del programa), 5648 bytes en el sobre
del runner (bytes de fichero puente request+response) y ~652 ms
medidos por el host (arranque del sandbox incluido en el sobre,
no en el programa). Tokens: NOT_RUN (no hay LLM en este bucle);
los bytes son un proxy declarado, nunca tokens.

## TASK-625: plan de datos Rust (recorrido normal, sin proveedor)

El recorrido de producto ya no es un programa JS: es un plan de
datos JSON (`--plan`) que `editor-code-mode` ejecuta en Rust
contra el MCP de confianza con los mismos permisos del puente
(allowlist derivada o `--allow-tool`, confinamiento de rutas,
presupuestos `--max-calls`/`--timeout-ms`, flags `game.*`
derivados). Sin sandbox, sin proveedor, sin Node y sin paquete
npm. Pasos: `{"id","tool","args"}`; una cadena de argumento de
la forma exacta `$paso.ruta.punteada` se resuelve desde el
resultado de un paso anterior. Ejemplo versionado del recorrido
plan→build→export→verify:
`crates/editor-application/tests/fixtures/code_mode_game_plan.json`.

```sh
editor-code-mode --project-dir /tmp/proj --plan plan.json \
  --allow-tool game.plan --allow-tool game.build \
  --allow-tool game.export --allow-tool game.verify
# envelope: outcome=completed, mode=data-plan, provider_url=null,
# sandbox_id=null, steps=[{id,tool,ok,result}, ...]
```

Corte exacto (qué sigue en JS y por qué): `--program` (y el
staging genérico `--bundle-dir` para ficheros explícitos del
llamante, usado por el harness de generators TASK-239) quedan
SOLO como ejecución aislada explícita de programas arbitrarios
dentro de OpenSandbox; sin proveedor configured/alcanzable se
rechazan fail-closed y nunca corren en el host. Migrar también
el huésped (imagen Node) a Rust es un cambio separado de imagen
e interfaz (R22) y no forma parte de TASK-625. Tests always-run
de la lane de planes: `data_plan_*` en
`crates/editor-application/tests/code_mode.rs` (escena compuesta,
game compose sin proveedor, rechazo por allowlist y por ruta,
límites/cancelación, repetición sin duplicar, validación).
