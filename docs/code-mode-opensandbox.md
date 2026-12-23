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

o por flags `--opensandbox-url` / `--opensandbox-api-key`.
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
