# Plan de distribución — Bevy 2D Editor para usuarios de internet

Estado: **candidato construido y verificado localmente, sin publicar**
(pipeline run `0b5bf942-7469-4d1e-a879-57dab4a09bf3`, SUCCESS; ver §8 con
las cifras literales). La publicación a GitHub Releases la ejecuta el
supervisor tras verificar los artefactos de `dist/` (ver §9). Este
documento es la cartera contractual de productos: qué se entrega, a quién,
por qué canal y con qué versión.

Decisión vigente respetada: **PipelineK local es la autoridad CI**
(`pipelines/ci/*.pipeline.kts`, TASK-121/TASK-188); 0 dependencia de
GitHub Actions. Este plan no crea un segundo CI: añade
`pipelines/release/release.pipeline.kts` siguiendo la misma convención DSL
(`pipeline { stages { stage { sh/dir } } }`) y reutiliza
`tools/wasm-build` (oráculo de empaquetado WASM, TASK-243) y el `justfile`.

## 1. Inventarios verificados (2026-12-24, solo lectura)

Cuatro superficies distintas, no confundidas entre sí:

| Inventario | Método | Resultado |
| --- | --- | --- |
| Git versionado | `git tag`, `git log`, `cargo metadata --no-deps` | Tags locales hasta `v0.110.11`; HEAD `ac8e690` en `main`; 9 crates workspace |
| Paquetes locales | `cargo metadata` (targets reales), manifiestos leídos | 8 binarios nativos + bundle web; sin binario de escritorio (ver §2) |
| Assets de GitHub Releases | `gh release list` + `gh release view v0.91.0 --json assets` | Última release `v0.91.0` con `assets: []`; exists desde v0.92 solo tags, sin releases. Hoy el usuario solo puede clonar y compilar |
| Registros remotos por coordenada | API pública `crates.io` y `registry.npmjs.org` (sondeo de solo lectura) | Ningún crate publicado en crates.io (`editor-model`, `editor-protocol`, `editor-application`, `editor-bevy`: "does not exist"); ningún paquete npm bajo los nombres sondeados |

## 2. Cartera de productos

Convención de estados: `confirmed` = producto real con consumidor y ruta de
instalación; `excluded` = no es producto publicable hoy (motivo explícito);
`blocked` = producto real cuya publicación exige correcciones previas.

Versión de esta release en toda la cartera: **`v0.110.12`** (propuesta, §3).
Los artefactos de esta construcción se nombran con esa versión; ver §3 para
el desajuste honesto con las versiones internas de los manifiestos.

### 2.1 Confirmados — se construyen en esta release

| Producto | Módulo | Consumidor | Canal primario | Artefacto |
| --- | --- | --- | --- | --- |
| Editor web (bundle) | `frontend/` + `crates/editor-wasm` (vía `editor-bevy`/`editor-application`) | Usuario de navegador (Chromium/Chrome) que autoalberga el estático | GitHub Releases (tarball) | `bevy2d-editor-<ver>-web.tar.gz` (identidad web independiente del triple nativo, TASK-520) |
| `editor-scene-cli` | `crates/editor-application` (`src/bin/editor-scene-cli.rs`, clap) | Agentes y scripts que crean/consultan escenas en un proyecto | GitHub Releases (tarball nativo) | `bevy2d-editor-<ver>-native-<target>.tar.gz` → `bin/` |
| `editor-mcp-server` | `crates/editor-application` (`src/bin/editor-mcp-server.rs`, clap + rmcp stdio) | Hosts MCP (Claude Code, Codex, etc.) contra un `--project-dir` | GitHub Releases (tarball nativo) | ídem, `bin/editor-mcp-server` |
| `editor-sdk-server` | `crates/editor-application` (`src/bin/editor-sdk-server.rs`, clap, NDJSON) | Transporte persistente del SDK TypeScript (sesiones runtime) | GitHub Releases (tarball nativo) | ídem, `bin/editor-sdk-server` |
| `editor-code-mode` | `crates/editor-application` (`src/bin/editor-code-mode.rs`, clap) | Agentes que ejecutan un programa JS compuesto dentro de OpenSandbox | GitHub Releases (tarball nativo) | ídem, `bin/editor-code-mode` |
| `editor-playtest-cli` | `crates/editor-application` (`src/bin/editor-playtest-cli.rs` + `playtest_cli.rs`) | CI/agentes que verifican replays headless (`verify`/`inspect`/`render-window`/`propose-correction`) | GitHub Releases (tarball nativo) | ídem, `bin/editor-playtest-cli` |
| `editor-doctor-cli` | `crates/editor-application` (`src/bin/editor-doctor-cli.rs` + `doctor_cli.rs`) | CI/agentes: Asset/Motion Doctor batch (`check`/`correct`/`impact`) | GitHub Releases (tarball nativo) | ídem, `bin/editor-doctor-cli` |
| `play-scene` | `crates/examples-bevy-harness` (`src/bin/play-scene.rs`) | Jugador/CI que reproduce una escena (`--scene` + `--script`/`--inputs`) | GitHub Releases (tarball nativo) | ídem, `bin/play-scene` |
| `ai-proxy` | `crates/ai-proxy` (`src/main.rs`, clap + axum) | Autoalbergador con clave OpenAI propia; el editor web le habla en loopback | GitHub Releases (tarball nativo) | ídem, `bin/ai-proxy` |

Notas por producto:

- **Editor web**: no existe binario de escritorio. `crates/editor-bevy` es
  una librería `rlib` (sin `[[bin]]` ni `main.rs`); la aplicación es
  navegador + WASM + OPFS. El bundle es un directorio estático
  (`frontend/dist/` tras `vite build`); el usuario lo sirve con cualquier
  servidor estático (README del paquete). Los proyectos de ejemplo
  (`examples/`) viven en el repo fuente: el bundle estático no los sirve
  por sí solo (limitación ya documentada en `frontend/vite.config.ts`,
  REQ-9); el README del paquete web lo declara.
- **Binarios nativos**: los 8 comparten un único tarball `native` porque se
  instalan juntos (p. ej. el SDK TS spawnea `editor-scene-cli`/
  `editor-sdk-server`/`editor-mcp-server` desde PATH; `editor-code-mode`
  localiza `editor-mcp-server` como hermano). Un tarball por binario
  duplicaría descargas sin contrato distinto. Plataforma de esta
  construcción: `x86_64-unknown-linux-gnu` (host de build); multiplataforma
  futuro = mismo pipeline en cada host, sin afirmar compatibilidad no
  probada.
- **`ai-proxy`**: `POST /v1/propose` exige token de sesión
  (`GET /v1/session`); `GET /v1/health` es abierto. Requiere
  `OPENAI_API_KEY` no vacía en el entorno del usuario; nunca se registra ni
  se devuelve. Smoke funcional sin coste: arranque en loopback + `/v1/health`.
- **`editor-code-mode`**: fail-closed por diseño (TASK-189): sin proveedor
  OpenSandbox alcanzable no ejecuta nada en el host. Su smoke funcional es
  `NOT_RUN` hasta disponer de proveedor; `--help`/`--version` sí se exigen.

### 2.2 Excluidos explícitamente

| Candidato | Estado | Motivo (evidencia) |
| --- | --- | --- |
| Binario de escritorio del editor | excluded | No existe: `editor-bevy` publica solo `rlib`; no hay target `bin`, ni Tauri/Electron, ni `Dockerfile`. El editor es web. Inventarlo aquí sería un producto falso |
| SDK TypeScript en npm | excluded (hoy) | `frontend/src/sdk/` no es un paquete: sin `package.json` propio, sin script de build a artefacto, sin `exports`/`bin`; `frontend/package.json` es `private: true`, nombre `bevy-2d-editor-spike`, versión `0.0.0`. Sondeo npm: sin paquete remoto. Ruta futura en §6 |
| Librerías Rust en crates.io | blocked | Producto real, publicación no viable sin correcciones de manifiesto (§5). No se finge con un ZIP en Releases: crates.io es el canal nativo de una librería Rust |
| Fuentes, tests, evidencias y dumps | excluded de todo artefacto | `src/`, `tests/`, `target/`, `node_modules/`, `docs/agent-first-*.md`, zips locales `bevy2d-*.zip` de la raíz, `.muse/worktrees`, `test-results/`, reportes Playwright, cache Vite. Permanecen en el source tree (historial Git y source archives automáticos de GitHub); nunca como asset subido a mano |

### 2.3 Librerías Rust (detalle para §5)

Miembros librería del workspace: `editor-model`, `editor-protocol`,
`editor-storage-web`, `editor-application` (lib), `editor-bevy`,
`editor-wasm` (`cdylib`+`rlib`; el `cdylib` alimenta el bundle web, no
crates.io), `gameplay-runtime`, `examples-bevy-harness` (lib + `play-scene`),
`ai-proxy` (lib + bin). Consumidor actual: el propio workspace y el bundle
WASM. Consumidor público potencial: integradores Bevy vía crates.io —
bloqueado hasta cumplir §5.

### 2.4 Plataforma mínima Linux soportada (TASK-521 / DIST-02)

**Declaración: Ubuntu 24.04 LTS (x86_64) o cualquier distribución con
glibc ≥ 2.39 es la plataforma mínima soportada para las herramientas
nativas Linux.** El suelo ABI es glibc 2.39; Ubuntu 24.04 LTS es la
distro de referencia (soporte estándar hasta 2029, glibc
2.39-0ubuntu8). Una baseline más conservadora (p. ej. Ubuntu 22.04 /
glibc 2.35) se descarta evidenciando: `editor-code-mode` ya enlaza
`pidfd_spawnp`/`pidfd_getpid` como débiles `@GLIBC_2.39` (std de Rust),
así que declarar 2.35 exigiría probar que esos símbolos débiles degradan
sin fallo en cada binario — no probado (`NOT_RUN`); 2.39 es el suelo
honesto más bajo verificable hoy.

Evidencia del fallo que esto corrige (release v0.110.13, host glibc
2.41; `evidencia/release-historica.txt` de R14): tres binarios exigían
`GLIBC_2.43` — el único símbolo a ese nivel es `atan2f` de libm —
enlazados en el host de build (glibc 2.44):

```text
editor-mcp-server: GLIBC_2.43   editor-scene-cli: GLIBC_2.43
editor-sdk-server: GLIBC_2.43   (resto ≤ 2.39)
./bin/editor-scene-cli: /lib/x86_64-linux-gnu/libm.so.6: version `GLIBC_2.43' not found (required by ./bin/editor-scene-cli)
exit=1
```

Mecanismo (sin cambiar la identidad de candidatos de TASK-520, que se
consume tal cual): `scripts/build-baseline.sh` compila y enlaza los
ocho binarios dentro de un contenedor Ubuntu 24.04 fijado por digest
(`docker/baseline-build/Dockerfile`: build-essential, libasound2-dev,
libwayland-dev, libxkbcommon-dev, libudev-dev), con el toolchain Rust
fijado del host montado read-only y verificado por su cadena completa
`rustc --version` dentro del contenedor; el enlazado contra libc/libm
2.39 acota los símbolos. El build va en `target/baseline/` (aislado del
`target/` del host), copia los binarios a `target/release/` para el
empaquetador, y cierra con el gate `scripts/check-abi.sh`: cualquier
referencia `GLIBC_* > 2.39` falla el stage nombrando binario y símbolo
(con diagnóstico accionable: reconstruir en baseline; nunca modificar
la glibc del sistema). El stage `native-build` de
`pipelines/release/release.pipeline.kts` usa este script (bajo `bld`
cuando está disponible). `scripts/smoke-baseline.sh <candidato>`
extrae el artefacto `native-package` declarado en el manifiesto y
ejecuta los ocho binarios en un contenedor Ubuntu 24.04 pelado con
`--network none` (sin compilador ni checkout); si un binario no arranca,
falla con la causa del loader nombrada e invalida el candidato para
esta plataforma.

Arranque real verificado sobre el candidato baseline
`0.110.13-74f59f605983-x86_64-unknown-linux-gnu` (build en contenedor,
4m14s; salidas literales):

```text
$ bash scripts/smoke-baseline.sh dist/candidates/0.110.13-74f59f605983-x86_64-unknown-linux-gnu
container: ldd (Ubuntu GLIBC 2.39-0ubuntu8.13) 2.39
BASELINE-SMOKE editor-scene-cli PASS --help exit=0 --version exit=0 (editor-scene-cli 0.110.13)
BASELINE-SMOKE editor-mcp-server PASS --help exit=0 --version exit=0 (editor-mcp-server 0.110.13)
BASELINE-SMOKE editor-sdk-server PASS --help exit=0 --version exit=0 (editor-sdk-server 0.110.13)
BASELINE-SMOKE editor-code-mode PASS --help exit=0 --version exit=0 (editor-code-mode 0.110.13)
BASELINE-SMOKE play-scene PASS --help exit=0 --version exit=0 (play-scene 0.110.13)
BASELINE-SMOKE ai-proxy PASS --help exit=0 --version exit=0 (ai-proxy 0.110.13)
BASELINE-SMOKE editor-doctor-cli PASS no-args usage error exit=2 ok:false JSON
BASELINE-SMOKE editor-playtest-cli PASS no-args usage error exit=2 ok:false JSON
BASELINE-SMOKE summary PASS=8 FAIL=0
```

Gate ABI sobre los bytes empaquetados (el mismo script, contra el
candidato histórico host, falla nombrando el símbolo — prueba negativa
ejecutada el mismo día):

```text
ABI editor-mcp-server elf=ELF64 glibc_max=2.43 baseline=2.39 FAIL symbol=atan2f
ABI editor-scene-cli  elf=ELF64 glibc_max=2.43 baseline=2.39 FAIL symbol=atan2f
ABI editor-sdk-server elf=ELF64 glibc_max=2.43 baseline=2.39 FAIL symbol=atan2f
ABI editor-scene-cli elf=ELF64 glibc_max=2.39 baseline=2.39 OK   (bytes baseline ya empaquetados)
0000000000000000 DF *UND* 0000000000000000 (GLIBC_2.2.5) atan2f   (objdump sobre el candidato baseline)
```

Coste de soporte: una imagen LTS fijada por digest + toolchain fijada
por cadena `rustc --version`; el runner de release necesita
podman/docker y una cache de registro cargo cebada (build offline
`--locked`). Sin artefacto musl: no se afirma compatibilidad musl
(`x86_64-unknown-linux-musl` no construido — `NOT_RUN`; exigiría probar
Bevy/audio, fuera del mecanismo adoptado). Los recorridos semánticos
completos (más allá del arranque) se certifican con DIST-05.

## 3. Versiones

- **Fuente única de SemVer (TASK-520):** `[workspace.package].version`
  de `Cargo.toml` raíz. `scripts/package-release.sh` exige que
  `frontend/package.json` y `RELEASE_VERSION` (si se pasa)
  coincidan exactamente con ella (TASK-629: el antiguo paquete
  `@bevy2d/editor-sdk` está retirado; los manifiestos nuevos ya no
  declaran `versions_checked.sdk` y los históricos se siguen
  leyendo), y
  rechaza cualquier discrepancia antes de staginar. Ya **no** se deriva
  la versión del último tag (el comportamiento anterior —siguiente
  patch tras el tag más nuevo— podía inventar una versión distinta de
  la declarada en los manifiestos): subir la versión de release es un
  cambio commiteado en los manifiestos, nunca una decisión del
  empaquetador. El tag previsto es `v<versión del workspace>`
  (`RELEASE_TAG`, si se pasa, debe coincidir); el supervisor crea el
  tag al publicar y este pipeline no taggea ni toca remotes. Que el
  tag exista y apunte a HEAD se registra en el manifiesto
  (`tag_exists`/`tag_points_at_head`) como dato de promoción (DIST-06),
  no como corrección silenciosa.
- **Árbol limpio o dirty declarado (TASK-520):** cambios rastreados o
  ficheros sin trackear hacen fallar el empaquetado. La única vía
  explícita es `RELEASE_ALLOW_DIRTY=1`, que conserva `dirty.patch`
  (`git diff HEAD --binary`) y la lista de untracked **dentro** del
  candidato y los hashea en el manifiesto: los bytes siempre declaran
  `commit` + parche exactos. La identidad de protocolo MCP
  (`protocolVersion`) se registra tal cual en el manifiesto y es
  independiente del SemVer de producto (nunca se deriva de él).
- Desajustes internos honestos (no se corrigen aquí porque exigen tocar
  manifiestos de crates, fuera del alcance de empaquetado y en árbol
  compartido con otro worker):
  - Workspace (`Cargo.toml` raíz): `version = "0.109.0"`, sin herencia por
    los miembros; cada crate declara su propia `0.1.0`.
  - Los binarios clap con atributo `version` reportarán `0.1.0`
    (`editor-scene-cli`, `editor-mcp-server`, `editor-sdk-server`,
    `editor-code-mode`); `ai-proxy` ni siquiera define `--version` (sin
    atributo `version` en su `#[command]`); `play-scene`,
    `editor-doctor-cli` y `editor-playtest-cli` no exponen `--version`.
  - `frontend/package.json`: `0.0.0` (privado).
- Mitigación en el candidato: cada tarball incluye `BUILD-INFO.txt` con
  `version=` (la del paquete), `commit=`, `tree=` (hash del árbol),
  `tree_state=` (clean/dirty-declared), `target=` (triple nativo real o
  `wasm32-unknown-unknown` en el web), `candidate_id=`, tag previsto,
  fecha UTC, `rustc=`/`cargo=` y hashes de lockfiles. Además, el
  candidato lleva `CANDIDATE-MANIFEST.json` generado desde los bytes
  reales stagizados (rol, target real, bytes y SHA-256 por artefacto y
  por binario, commit/tree, lockfiles, toolchain completa), que
  `scripts/verify-release-candidate.sh` recomputa y contrasta antes de
  ejecutar nada. (Histórico: en el momento de redactar §3 el
  `--version` interno aún decía `0.1.0`; hoy los crates heredan la
  versión del workspace y `--version` reporta la versión del paquete.)
- Recomendación al supervisor antes de publicar (decisión suya):
  bumpear manifiestos a la versión del tag en un commit separado, o publicar
  el candidato tal cual documentando el desajuste en las release notes.

## 4. Composición de paquetes (allowlist)

Construir una vez por revisión; cada paquete lleva licencias del repo
(`LICENSE-MIT` + `LICENSE-APACHE`, raíz) y README mínimo de instalación.

`bevy2d-editor-<ver>-native-<target>.tar.gz`:

```text
bevy2d-editor-<ver>-native-<target>/
  bin/{ai-proxy, editor-code-mode, editor-doctor-cli, editor-mcp-server,
       editor-playtest-cli, editor-scene-cli, editor-sdk-server, play-scene}
  LICENSE-MIT  LICENSE-APACHE  README.md  BUILD-INFO.txt
```

`bevy2d-editor-<ver>-web.tar.gz` (**migración TASK-520:** antes el nombre
llevaba el triple nativo, `<ver>-web-<target>`; el web ya no hereda la
identidad del triple nativo):

```text
bevy2d-editor-<ver>-web/
  index.html  assets/* (JS + WASM del editor vía tools/wasm-build)
  LICENSE-MIT  LICENSE-APACHE  README.md  BUILD-INFO.txt
```

**Candidato aislado (TASK-520):** ambos tarballs aterrizan en
`dist/candidates/<ver>-<commit12>-<target-nativo>/` junto a
`CANDIDATE-MANIFEST.json` (rol, target real, bytes, SHA-256 por
artefacto y por binario, commit/tree, hashes de `Cargo.lock` y
`frontend/package-lock.json`, toolchain, `versions_checked`). Ese
directorio es exclusivo de esa identidad: reconstruir sobre un
candidato existente se rechaza (salvo `RELEASE_FORCE_CANDIDATE=1`
explícito) y el staging usa un `mktemp` privado, nunca un `dist/stage`
compartido. Resolución de target estricta: con `RELEASE_TARGET` solo se
aceptan salidas de `$CARGO_TARGET_DIR/<triple>/release/` (un build cruzado
jamás se satisface desde el directorio de host).

`SHA256SUMS`: **por candidato**, solo sus dos tarballs, verificable con
`sha256sum -c SHA256SUMS` dentro del directorio del candidato
(integridad respecto al manifiesto; **no** es firma ni atestación SLSA
— ver §7). Migración: deja de existir el `dist/SHA256SUMS` agregado
sobre todos los tarballs históricos; ningún consumidor debe globear
`dist/*.tar.gz` (el verificador exige el directorio de candidato
explícito y rechaza selección por glob). Prueba barata de este contrato
(dos versiones, dos targets, outputs cruzados, ficheros no declarados):
`bash scripts/test-release-candidate-identity.sh`.

Explícitamente fuera de ambos paquetes: código fuente y tests, `target/`,
`node_modules/`, `.git/`, evidencias/docs de sesión, dumps, zips locales de
backlog de la raíz, y el stamp de PipelineK. Nada de rutas absolutas ni
`..`: los tarballs se crean desde el directorio de staging con la carpeta
del producto como raíz.

WASM del bundle: **perfil release** (`wasm-pack build --release`, ruta del
`justfile` `wasm-release` bajo `bld`), no la ruta dev que CI ejercita a
diario vía `tools/wasm-build ensure`. Motivo medido en la primera ejecución
del candidato (§8): el WASM dev de este árbol mide 27,34 MB gzip y supera
el presupuesto ADR-0029 de 27,00 MB que `check-bundle-size.mjs` aplica; el
de release mide 11,54 MB gzip (sin `wasm-opt`: el metadata
`wasm-opt = false` añadido a `crates/editor-wasm/Cargo.toml` para esta
construcción, misma elección que ya tenían `editor-bevy` y
`editor-application`, evita depender del `wasm-opt` del host). Efecto
colateral autolimitado: el stamp dev de `frontend/src/wasm/.pipeline-stamp`
deja de corresponder con los bytes empaquetados, así que el siguiente
`ensure` de CI reempaquetará el perfil dev por sí mismo. La deriva del
presupuesto dev en CI (27,34 > 27,00 MB) queda como hallazgo para sus
dueños (§10); este pipeline no la enmascara porque no usa esa ruta.

## 5. Canales y contratos de registro

| Producto | Canal primario | Secundario / condición | Estado del contrato |
| --- | --- | --- | --- |
| Binarios nativos + bundle web | GitHub Releases (assets subidos expresamente) | — | Listo: este pipeline produce los assets; subida manual del supervisor (§9). Distinto del "Source code (zip/tar.gz)" automático, que no se toca |
| Librerías Rust | crates.io | — (un ZIP en Releases no sustituye al crate) | **Blocked**: correcciones de manifiesto abajo + publicación con cuenta del operador (fuera de este encargo) |
| SDK TypeScript | npm | — | **Excluded hoy**: crear paquete real (abajo) antes de hablar de registro |
| Imagen OCI | — | — | No existe contenedor del producto; sin canal |

Correcciones exigidas antes de cualquier `cargo publish` (no aplicadas
aquí; requieren editar `crates/*/Cargo.toml`):

1. `license`, `description` y `repository` ausentes en `ai-proxy`,
   `editor-protocol`, `editor-storage-web` y `editor-wasm` (crates.io los
   exige en la práctica: SPDX válido, descripción, repo).
2. SPDX inválido `"MIT OR Apache-2.2"` en `examples-bevy-harness` y
   `gameplay-runtime` (no existe `Apache-2.2`; debe ser `Apache-2.0` o la
   expresión SPDX equivalente que ya usan los demás crates).
3. Versiones en `0.1.0` para todo el grafo: publicable como conjunto
   `0.1.0`, pero incoherente con el tren `v0.110.x` y con lo que reportan
   los binarios; decidir bump coordinado o publicación `0.1.0` consciente,
   y verificar con `cargo publish --dry-run` por crate (las dependencias
   por path se reescriben a la versión declarada al publicar).
4. `editor-wasm` (`cdylib`+`rlib`): publicar solo si se quiere el `rlib`
   como librería; el `cdylib` WASM no es artefacto crates.io.

### 5.1. Decisión de nombres de publicación crates.io (TASK-348, 2026-12-25)

**Decidido: familia `bevy2d-*` para los nombres de paquete crates.io.**
El nombre `ai-proxy` ya está ocupado en crates.io por otro proyecto, así
que publicar el grafo con los nombres actuales es imposible para ese
crate y dejaría el resto sin marca común. Sondeo de solo lectura de la
API pública de crates.io el 2026-12-25 (TASK-348): `ai-proxy` → HTTP 200
(existe, confirma el sondeo del 2026-12-24 de TASK-348); los nueve
nombres `bevy2d-*` de la tabla → HTTP 404 (sin registrar en esa fecha).
Un 404 no reserva el nombre: hay que re-verificarlo en el momento del
renombrado y de la publicación.

| Crate actual (`crates/`) | Nombre de publicación crates.io |
| --- | --- |
| `ai-proxy` | `bevy2d-ai-proxy` |
| `editor-model` | `bevy2d-editor-model` |
| `editor-protocol` | `bevy2d-editor-protocol` |
| `editor-application` | `bevy2d-editor-application` |
| `editor-bevy` | `bevy2d-editor-bevy` |
| `editor-storage-web` | `bevy2d-editor-storage-web` |
| `editor-wasm` | `bevy2d-editor-wasm` |
| `examples-bevy-harness` | `bevy2d-examples-harness` |
| `gameplay-runtime` | `bevy2d-gameplay-runtime` |

Regla: prefijo `bevy2d-` + nombre actual, con la única simplificación de
`examples-bevy-harness` → `bevy2d-examples-harness` para no duplicar la
marca. Consecuencias y límites:

1. Ningún `cargo publish` usará los nombres actuales: el renombrado de
   manifiestos (`name` en `crates/*/Cargo.toml` y referencias entre
   crates del workspace) se aplicará en una tarea dedicada antes del
   `cargo publish --dry-run` de TASK-315; esta decisión no renombra nada
   hoy ni ejecuta ninguna publicación.
2. Los nombres de binario de los tarballs de release (`bin/ai-proxy`,
   `bin/editor-scene-cli`, …; §4) no cambian: la decisión afecta solo a
   los nombres de paquete crates.io.
3. §5 sigue **Blocked** por las correcciones 1–4 de arriba; esta
   decisión cierra únicamente el punto de nombres.

SDK npm: **retirado (TASK-629, RS-05)**. El paquete
`@bevy2d/editor-sdk` (`frontend/src/sdk`) ya no existe en el repo:
sin release npm nueva ni alias de compatibilidad, y los manifiestos
de candidato nuevos no llevan `versions_checked.sdk` (los históricos
se siguen leyendo). Los consumidores migran a Rust
(`examples/rust-consumer`), CLI, MCP o el protocolo NDJSON de
`editor-sdk-server`.

## 6. Pipeline (PipelineK, sin publicación)

`pipelines/release/release.pipeline.kts` (validada con
`pipelinek validate --compile-only` y registrada en la lista de validación
de `pipelines/ci/quick.pipeline.kts`). Etapas:

1. `preflight` — `git rev-parse HEAD`, `git describe --tags --always`,
   presencia de herramientas (`bld`, `pipelinek`, `wasm-pack`, `node`,
   `cargo`, `rustc`, `curl`, `python3`, `tar`) y versiones.
2. `native-build` — una sola invocación release:
   `CARGO_TARGET_DIR=$PWD/target bld rust cargo build --release --locked -p ai-proxy -p editor-application -p examples-bevy-harness`
3. `web-bundle` — primero el WASM de release:
   `cd crates/editor-wasm && bld rust wasm-pack build --target web --release --out-dir ../../frontend/src/wasm`
   (ruta `justfile wasm-release` bajo `bld`; el plugin wasm-pack de Vite
   solo actúa en dev-server, así que `vite build` no lo pisa). Después, en
   `frontend/`: guarda de reutilización de `node_modules` (mismo patrón
   que `ci/full`) y
   `npx tsc && npx vite build && node scripts/check-bundle-size.mjs`.
4. `package` — `bash scripts/package-release.sh` (versión desde el
   workspace con rechazo de discrepancias y de árbol no limpio salvo
   dirty declarado; staging privado `mktemp`; tarballs, `SHA256SUMS` y
   `CANDIDATE-MANIFEST.json` en `dist/candidates/<candidate-id>/`; la
   ruta elegida queda en `dist/.candidate-dir` y el log en
   `dist/package.log`). Autodetección de salidas ausentes con error
   ruidoso; un target cruzado nunca se satisface desde el host.
5. `consumer-smoke` — `bash scripts/verify-release-candidate.sh
   "$(cat dist/.candidate-dir)"` (§8): valida primero la identidad del
   manifiesto contra los bytes y solo después extrae/smokea. Falla la
   etapa si cualquier smoke es FAIL; reintentar tras fallo debe ser
   solo la etapa de packaging/smoke, nunca reconstruir bytes ya
   validados en silencio.
6. `checksums` — `ls -l` del candidato, volcado de su `SHA256SUMS`,
   `sha256sum -c` dentro del candidato y validación JSON del manifiesto.

Sin etapa de publicación a propósito: los adaptadores reales de subida
(`gh release upload`, `cargo publish`, `npm publish`) exigen autorización y
credenciales del operador por canal y se ejecutan desde el supervisor
(§9). `archiveArtifacts` no se usa: conservar artefactos locales no es
publicar.

Comandos exactos:

```sh
bld rust pipelinek run pipelines/release/release.pipeline.kts   # o: just release
bash scripts/package-release.sh                                  # solo empaquetar (salidas ya construidas)
bash scripts/verify-release-candidate.sh dist/candidates/<candidate-id>  # solo smoke del candidato (dir explícito)
bash scripts/test-release-candidate-identity.sh                  # prueba barata de identidad (TASK-520)
```

`dist/` está en `.gitignore` (raíz): es salida de build, nunca se versiona.

## 7. Integridad y procedencia

- `SHA256SUMS` **por candidato** en `dist/candidates/<candidate-id>/`,
  solo sobre los dos tarballs de ese candidato (nunca un agregado que
  mezcle candidatos); se auto-verifica en la etapa `package` y en
  `checksums`. `CANDIDATE-MANIFEST.json` enumera rol, target real,
  bytes y SHA-256 de cada artefacto (y de cada binario), commit/tree,
  estado del árbol (clean o dirty con parche hasheado), hashes de
  lockfiles, toolchain y versiones contrastadas; el verificador lo
  recomputa desde los bytes y rechaza ficheros no declarados o
  `BUILD-INFO` que no coincidan antes de ejecutar nada.
- `BUILD-INFO.txt` dentro de cada tarball vincula bytes ↔ versión de
  paquete ↔ commit fuente ↔ target ↔ toolchain ↔ `candidate_id`. Un
  SHA256 autocreado prueba integridad respecto a su manifiesto; **no**
  se atribuye nivel SLSA ni firma alguna (no hay firmante configurado
  en este pipeline).
- SBOM (TASK-318, ejecutado): `scripts/generate-sbom.mjs` genera un
  CycloneDX 1.5 desde `cargo metadata` (grafo completo con aristas:
  658 paquetes = 9 miembros workspace + 649 de registro) +
  `frontend/package-lock.json` (405 paquetes npm; sin aristas npm: el
  lockfile guarda nombres directos, no rutas resueltas — 1063 componentes
  en total), con herramienta, timestamp, commit y tag fuente en
  `metadata` y orden estable por codepoint (determinista salvo timestamp;
  `serialNumber` derivado del commit). Correspondencia con el tag,
  medida (no asumida): el `Cargo.lock` de `v0.110.12` (`0dd29f1`) y el de
  HEAD comparten el mismo conjunto de 658 paquetes (name+version+source
  idénticos; SHA-256 `a976b1b9…` vs `281af7b5…`), pero difieren en
  aristas — solo inserciones, +7 líneas: `ai-proxy` ganó la arista
  `getrandom` y `editor-wasm` ganó `clap`, `examples-bevy-harness`,
  `hex`, `rmcp`, `sha2`, `tokio` (`git diff v0.110.12 HEAD -- Cargo.lock`);
  `frontend/package-lock.json` es byte-idéntico en ambos (SHA-256
  `b8312ac6…`, diff vacío). Por tanto el SBOM se generó desde el árbol
  taggeado, no desde el actual: `git archive v0.110.12 | tar -x -C $WORK`
  + `node scripts/generate-sbom.mjs --src "$WORK" --commit
  "$(git rev-parse v0.110.12)" --tag v0.110.12 --out
  dist/bevy2d-editor-0.110.12-sbom.cyclonedx.json`. Artefacto:
  `dist/bevy2d-editor-0.110.12-sbom.cyclonedx.json` (531451 bytes,
  SHA-256 `5a3741ebb64c45d08bfdfdac386890c946c6a46a6ed4270fc2052f560d044386`;
  `dist/` gitignored), validado (parse JSON, campos mínimos CycloneDX,
  purl en registro/npm y ausente a propósito en miembros workspace,
  aristas del tag sin fugas posteriores), listo para subir como asset
  por el supervisor. Un SBOM enumera componentes; **no** es atestación
  SLSA ni sustituye a la firma.
- Firma (TASK-318): **rechazada con motivo registrado; no se simula**.
  `cosign` v3.1.6 está instalado en esta máquina y Fulcio/Rekor responden
  (sondeos HTTPS de solo lectura: Fulcio 404 en raíz, Rekor 200), pero la
  firma keyless exige (1) aceptar interactivamente los términos de
  Sigstore en nombre del titular y (2) autenticación OIDC
  interactiva (navegador o flujo de dispositivo) con una identidad
  personal Google/GitHub/Microsoft, cuyo correo queda registrado en el
  log inmutable de Rekor. Intento acotado observado:
  `cosign sign-blob --bundle <tmp>/bundle.json dist/SHA256SUMS` (sin
  stdin interactivo) → `Error: signing dist/SHA256SUMS: user declined
  the prompt`, exit 1, sin bundle. No hay token OIDC (`--identity-token`),
  pareja de claves cosign ni credenciales KMS aprovisionadas para este
  repo en el entorno. Firmar con una clave efímera autogenerada
  produciría una identidad autoafirmada sin ancla de confianza — para
  quien verifica, un hash disfrazado de firma —: rechazado. El
  `SHA256SUMS` ya publicado no se ha tocado. Cuando el operador decida
  su identidad, la firma es un paso interactivo suyo:
  `cosign sign-blob --bundle dist/SHA256SUMS.cosign-bundle.json dist/SHA256SUMS`,
  y el bundle se sube como asset junto al SBOM.
- Reproducibilidad: no se fuerza `SOURCE_DATE_EPOCH`; los tarballs ordenan
  entradas (`--sort=name`, owner/group 0). Dos construcciones limpias no
  producen necesariamente el mismo digest (fecha en BUILD-INFO, mtimes);
  por eso el candidato se promueve tal cual tras el smoke, sin regenerar.

## 8. Verificación de consumo (ejecución real)

Ejecución real (2026-12-24, host `x86_64-unknown-linux-gnu`, rustc
1.99.0, wasm-pack 0.14.0, node v25.9.0, PipelineK 0.103.0). Historial
honesto de intentos sobre la misma revisión de código:

- Run 1 (`59b803f9-...`, FAILURE): nativo OK (6m57s); `vite build` OK pero
  `check-bundle-size` rojo — WASM **dev** 27,34 MB gzip > presupuesto
  27,00 MB. Causa raíz: ruta dev de CI inadecuada para un artefacto de
  distribución. Corrección: etapa web a WASM de release (§4/§6).
- Run 2 (`046694ff-...`, FAILURE): `wasm-pack --release` murió en el paso
  `wasm-opt` (shim asdf sin versión de binaryen configurada, exit 126).
  Corrección: metadata `wasm-opt = false` en `crates/editor-wasm/Cargo.toml`
  (único toque a un fichero de crate en este encargo; sin cambio de
  dependencias ni de `Cargo.lock`).
- Run 3 (`0b5bf942-7469-4d1e-a879-57dab4a09bf3`, **SUCCESS**,
  `PIPELINE_EXIT=0`): las 6 etapas en verde. Presupuesto medido:
  `initial JS: 197.10 KB gzip (budget 380 KB)`,
  `total JS: 443.75 KB gzip (budget 800 KB)`,
  `WASM: 11.54 MB gzip (budget 27.00 MB)`.

Artefactos producidos en `dist/` (commit fuente `67cd5b7`, registrado en
cada `BUILD-INFO.txt`):

| Artefacto | Bytes | SHA-256 |
| --- | --- | --- |
| `bevy2d-editor-0.110.12-native-x86_64-unknown-linux-gnu.tar.gz` | 86.720.242 | `2dcdb44162bd475ce78fa985267f4dab33464f9ee324ab34971a5e409655e7bf` |
| `bevy2d-editor-0.110.12-web-x86_64-unknown-linux-gnu.tar.gz` | 12.957.856 | `a64c9f0c7f2170fdda6ec0ac49e46aa4d0412bd81cde6be4b84cdb5fa6cb8ffe` |
| `SHA256SUMS` | 257 | (verifica ambos con `sha256sum -c`) |

Composición inspeccionada con `tar -tzf`: paquete nativo con los 8
binarios en `bin/` + `LICENSE-MIT`/`LICENSE-APACHE`/`README.md`/
`BUILD-INFO.txt`; paquete web con `index.html` + `assets/` (JS, CSS,
fuentes y `editor_application_bg-*.wasm`) + mismas licencias/README/
BUILD-INFO. `tree=tracked-dirty` en BUILD-INFO: el candidato se construyó
con el pipeline y los scripts aún sin commitear (cinco commits ajenos
aterrizaron en `main` durante la construcción; el código compilado es el
del HEAD registrado). Tras commitear este encargo, el supervisor puede
re-ejecutar el pipeline para un candidato con árbol limpio, o aceptar este
con la trazabilidad que BUILD-INFO ya declara.

Método (el de `scripts/verify-release-candidate.sh`): directorio limpio
temporal fuera del repo (`mktemp -d`, eliminado al salir), extracción de
los tarballs de `dist/`, y ejecución solo de los bytes extraídos:

- `editor-scene-cli`: `--help`/`--version`, `create`+`get` sobre proyecto
  temporal, `capabilities`.
- `editor-mcp-server`: `--help`/`--version`, `initialize` JSON-RPC por
  stdio con resultado.
- `editor-sdk-server`: `--help`/`--version`, ciclo `session.close`/EOF.
- `editor-code-mode`: `--help`/`--version`; funcional `NOT_RUN` sin
  proveedor OpenSandbox (SKIP declarado, nunca PASS).
- `editor-doctor-cli` / `editor-playtest-cli`: contrato de uso sin
  argumentos (exit 2, JSON `ok:false` en stderr).
- `play-scene`: `--help` + partida scripteada ganadora sobre
  `examples/forest-adventure` copiada al dir limpio (`RESULT …`, exit 0).
- `ai-proxy`: `--help`; arranque loopback con clave dummy y
  `GET /v1/health` → 200, sin llamada al proveedor. `--version` se registra
  tal cual (INFO): hoy no existe en este crate.
- Bundle web: servidor estático `python3 -m http.server` sobre lo
  extraído; `GET /`, entry JS y asset WASM → 200 con content-type registrado.

Resultado literal por producto (run 3, `verify: PASS=18 FAIL=0 SKIP=1`):

```text
SMOKE editor-scene-cli PASS --help/--version exit 0 (editor-scene-cli 0.1.0)
SMOKE editor-scene-cli PASS create+get round-trip in clean project dir
SMOKE editor-scene-cli PASS capabilities inventory JSON printed
SMOKE editor-mcp-server PASS --help/--version exit 0
SMOKE editor-mcp-server PASS initialize answered with a result over stdio
SMOKE editor-sdk-server PASS --help/--version exit 0
SMOKE editor-sdk-server PASS session.close/EOF lifecycle exit 0
SMOKE editor-code-mode PASS --help exit 0
SMOKE editor-code-mode PASS --version exit 0
SMOKE editor-code-mode SKIP functional run NOT_RUN: needs a reachable OpenSandbox provider (fail-closed by design)
SMOKE editor-doctor-cli PASS no-args usage error exit 2 with ok:false JSON
SMOKE editor-playtest-cli PASS no-args usage error exit 2 with ok:false JSON
SMOKE play-scene PASS --help exit 0
SMOKE play-scene PASS scripted win.txt playthrough exit 0 (RESULT outcome=win score=3/3 ticks=21 player=(300,40) scene=scene.json)
SMOKE ai-proxy PASS --help exit 0
SMOKE ai-proxy INFO --version exit=2 (error: unexpected argument '--version' found) [no clap version attr in this crate; see distribution-plan]
SMOKE ai-proxy PASS loopback start + GET /v1/health 200 (dummy key, no provider call)
SMOKE web-bundle PASS GET / 200 (604 bytes index)
SMOKE web-bundle PASS JS entry /assets/index-CkIMkY_P.js 200
SMOKE web-bundle PASS WASM /assets/editor_application_bg-CutN1K79.wasm 200 content-type=application/wasm
```

El `INFO` de `ai-proxy --version` confirma en bytes lo declarado en §3:
ese crate no define atributo `version` de clap, así que `--version` es un
error de uso (exit 2), no un PASS disfrazado. El único SKIP es el funcional
de `editor-code-mode`, `NOT_RUN` por diseño fail-closed sin proveedor
OpenSandbox.

## 9. Publicación (supervisor, no ejecutada aquí)

Desde TASK-525, el paso previo obligatorio a esta sección es la
promoción local de §12 (`scripts/promote-release.sh`): produce el
directorio de release con la lista exacta de assets y los gates de
identidad/certificación ya verificados. Los comandos siguientes son el
acto externo de publicación del supervisor/operador (frontera de
autorización en §12); no se ejecutan desde ningún script.

Con el candidato verificado en §8 y la decisión de versión de §3 tomada:

```sh
# 1) Tag (si el supervisor decide taggear el candidato tal cual):
git tag v0.110.12 <commit-del-candidato>
# 2) Release con assets expresos del candidato aislado (nunca el ZIP de
#    workspace a mano ni un glob sobre dist/):
CAND=dist/candidates/<candidate-id>
gh release create v0.110.12 "$CAND"/*.tar.gz "$CAND"/SHA256SUMS "$CAND"/CANDIDATE-MANIFEST.json \
  --title "Bevy 2D Editor v0.110.12" --notes-file <notas>
# 3) Verificación remota: lista exacta de assets (excluidos los source
#    archives automáticos) y hashes contra el SHA256SUMS del candidato:
gh release view v0.110.12 --json assets
# 4) Consumo remoto: descargar los assets publicados a un dir limpio
#    formando de nuevo el directorio del candidato (tarballs +
#    SHA256SUMS + CANDIDATE-MANIFEST.json) y re-correr el smoke:
#    bash scripts/verify-release-candidate.sh <dir-del-candidato>
```

Éxito parcial por canal se reporta por canal; `PUBLISHED` no equivale a
`CERTIFIED`: la certificación (gates completos sobre la revisión taggeada)
es autoridad separada.

## 10. Bloqueos y siguientes pasos

1. **Sin publicar a propósito**: ningún canal remoto ha recibido bytes en
   este encargo (`gh release`, crates.io y npm intactos).
2. **Versiones internas incoherentes** (§3): bumpear manifiestos o aceptar
   `0.1.0` documentado; añadir `version` a `ai-proxy` si se quiere
   `--version` uniforme.
3. **crates.io bloqueado** hasta aplicar las 4 correcciones de §5 y
   verificar `cargo publish --dry-run`; requiere cuenta/token del operador.
4. **npm excluido** hasta crear el paquete SDK (§5).
5. **Deriva del presupuesto WASM dev en CI**: la ruta dev (la de
   `ci/full` vía `tools/wasm-build ensure`) mide 27,34 MB gzip frente a un
   presupuesto de 27,00 MB en este árbol; el pipeline de release ya lo
   evita con WASM de release (§4), pero la autoridad CI sigue expuesta a
   ese rojo hasta recalibrar el presupuesto o podar el grafo dev.
6. **Toque a crate exigido por el empaquetado** (único en este encargo):
   metadata `[package.metadata.wasm-pack.profile.release] wasm-opt = false`
   en `crates/editor-wasm/Cargo.toml`, sin cambio de dependencias; sin él,
   `wasm-pack build --release` depende de un `wasm-opt` del host que los
   shims asdf de esta máquina no proporcionan (run 2, §8).
7. **Multiplataforma (TASK-317, declarado 2026-12-24 sobre HEAD
   `1984d98`)**: la release `v0.110.12` solo cubre Linux x86_64 gnu +
   bundle web. Cada plataforma lleva su fila y su evidencia o su
   `NOT_RUN`; ningún smoke no ejecutado se declara PASS, ningún promedio
   entre plataformas y ningún build cruzado se simula.

   | Target | Estado en v0.110.12 | Smoke | Motivo exacto / qué haría falta |
   | --- | --- | --- | --- |
   | `x86_64-unknown-linux-gnu` (nativo) | **Publicado**: `bevy2d-editor-0.110.12-native-x86_64-unknown-linux-gnu.tar.gz` | Ejecutado: PASS=18 FAIL=0 SKIP=1 (§8, run 3); assets remotos verificados con `gh release view v0.110.12` (solo este nativo + web + `SHA256SUMS` + SBOM) | Construido en el host `x86_64-unknown-linux-gnu` con glibc dinámica del host (glibc 2.44 observada en esta máquina). Consumidor: Linux x86_64 con glibc compatible. Nota histórica (superada por TASK-521, §2.4): aquella construcción host no declaraba suelo mínimo probado; desde TASK-521 el suelo declarado y verificado es Ubuntu 24.04 LTS/glibc 2.39 y el build de release corre en ese entorno fijado. Sin artefacto musl (`x86_64-unknown-linux-musl` no construido — `NOT_RUN`) |
   | Web (bundle estático WASM/JS) | **Publicado**: `bevy2d-editor-0.110.12-web-x86_64-unknown-linux-gnu.tar.gz` (el sufijo es el host de build, no una restricción de SO del consumidor) | Ejecutado: `GET /`, entry JS y asset WASM → 200 (§8) | Consumidor: navegador Chromium-class en cualquier SO (§4). No existe binario de escritorio; el bundle no es un artefacto por SO |
   | `aarch64-apple-darwin` | **FUERA — `NOT_RUN`** | No ejecutado | Sin host macOS en este entorno: la stdlib de rustup está instalada, pero no hay linker ni SDK de Apple (`x86_64-apple-darwin-clang` y `aarch64-apple-darwin-clang` ausentes; el `clang` presente es el de Linux, sin SDK de macOS). Haría falta: host macOS Apple Silicon con Xcode Command Line Tools (el SDK de Apple solo puede emplearse en hardware Apple), GNU tar/coreutils (ver auditoría), pipeline nativo en ese host y smoke allí. Re-sondeo TASK-531 (2026-12-27): sin cambio de estado — sigue sin SDK/linker Apple en este host; evidencia y desbloqueo exacto en la actualización TASK-531 al final de este punto 7 |
   | `x86_64-apple-darwin` | **FUERA — `NOT_RUN`** | No ejecutado | Mismo motivo que la fila anterior para Intel: sin host macOS ni SDK/linker de Apple en este entorno. Haría falta: host macOS (Intel o Apple Silicon) con Xcode Command Line Tools + GNU tar/coreutils, pipeline nativo en ese host y smoke allí |
   | `x86_64-pc-windows-gnu` | **FUERA — `NOT_RUN`** | No ejecutado | La stdlib de rustup está instalada, pero no hay linker mingw (`x86_64-w64-mingw32-gcc` ausente) ni host Windows para ejecutar el smoke (que además asume nombres sin `.exe`, ver auditoría). Haría falta: host Windows con Git Bash/MSYS2 y mingw (pipeline nativo y smoke allí), o mingw en Linux solo para compilar **más** un host Windows para el smoke; el artefacto seguiría siendo `.tar.gz` (sin ZIP). Re-sondeo TASK-531 (2026-12-27): build cruzado intentado y fallido por `dlltool` mingw ausente (EXIT=101, literal abajo); estado sin cambio: compilado NO, arrancado `NOT_RUN` |
   | `x86_64-pc-windows-msvc` | **FUERA — `NOT_RUN`** | No ejecutado | Ni siquiera está instalado el target en rustup (solo consta `x86_64-pc-windows-gnu`) y no hay MSVC en un host Linux. Haría falta: host Windows con Visual Studio Build Tools (MSVC), `rustup target add x86_64-pc-windows-msvc`, que el runner `sh` de PipelineK funcione allí y smoke en ese host |

   Auditoría de la parametrización por target (HEAD `1984d98`):

   - Selección del triple y nombres: `scripts/package-release.sh:31`
     (`TRIPLE` desde `RELEASE_TARGET` o del host de `rustc -vV`),
     `bevy2d-editor-$VERSION-native-$TRIPLE` / `-web-$TRIPLE` en `:35-36`
     y `target=$TRIPLE` en `BUILD-INFO.txt` (`:76`). Con
     `RELEASE_TARGET=aarch64-apple-darwin` el pipeline generaría
     `bevy2d-editor-<ver>-native-aarch64-apple-darwin.tar.gz` (y lo propio
     para `x86_64-apple-darwin`, `x86_64-pc-windows-gnu` y
     `x86_64-pc-windows-msvc`): verificado con stubs (abajo), **no** con
     builds reales, que nunca se han ejecutado para esos targets.
   - El pipeline es nativo del host, no cross: `cargo build` sin
     `--target` en `pipelines/release/release.pipeline.kts:32`, empaquetado
     sin `RELEASE_TARGET` explícito en `:57-62`; el único `--target` del
     fichero es `wasm-pack --target web` (`:46`), ajeno al triple Rust.
     La parametrización real es «mismo pipeline nativo en cada host»;
     fijar `RELEASE_TARGET` en Linux solo reetiqueta el sufijo, no compila
     para otro SO.
   - Huecos con asunciones Linux corregidos aquí solo donde el cambio es
     mínimo y seguro (`scripts/package-release.sh`): la salida se resuelve
     también desde `target/<triple>/release/` (builds con `--target`) y con
     sufijo `.exe` en Windows (`:42-47`, `:55`, `:56`, `:85-86`) — antes
     ambos layouts caían en `MISSING` ruidoso sin artefacto falso, ahora se
     empaquetan si existen — y el README del paquete nativo ya no hardcodea
     `x86_64-unknown-linux-gnu` (remite a `BUILD-INFO.txt`). Verificación
     local con un árbol stub temporal (ejecutables ficticios solo para
     probar resolución de rutas/nombres: layouts `target/release/`
     nativo, `target/<triple>/release/` cruzado y `*.exe` de Windows
     producen el tarball con el nombre del triple y `bin/` correcto, y la
     ausencia de binarios sigue saliendo con exit ≠ 0 sin generar
     artefacto). Los stubs no prueban compilación ni ejecución cruzada.
   - Huecos declarados y **no** corregidos aquí (exigen un host real, no un
     parche a ciegas): formato único `.tar.gz` creado con tar GNU
     (`--sort=name --owner=0`, `scripts/package-release.sh:177-179`) y
     `sha256sum` (`:182`; también `pipelines/release/release.pipeline.kts:49`
     y `:71`) — en macOS estándar equivalen a BSD tar/`shasum -a 256`, así
     que hace falta GNU coreutils/tar o adaptar; el smoke consume
     `timeout` (coreutils GNU) y nombres sin `.exe`
     (`scripts/verify-release-candidate.sh:48-49` y siguientes), por lo que
     en Windows ni siquiera localiza los binarios; no se produce ZIP (en
     Windows el `.tar.gz` se abriría con bsdtar/Git Bash). Nada de esto se
     ha ejecutado en macOS ni en Windows: `NOT_RUN` en ambas.
   - Coherencia de lo ya publicado (sin tocar): `README.md:49` limita el
     Download a «Tested platform: `x86_64-unknown-linux-gnu`» y las notas
     de la release `v0.110.12` verificadas con
     `gh release view v0.110.12 --json assets,body` listan solo el nativo
     Linux, el web, `SHA256SUMS` y el SBOM, declarando «Other platforms
     are not claimed yet». Ninguno promete macOS/Windows; por eso ni el
     README ni la release publicada cambian en esta tarea.

   **Actualización de evidencia (TASK-531/DIST-12, 2026-12-27; HEAD
   `7e997a15e966…`, árbol sucio con 293 entradas ajenas sin commitear —
   los builds de sondeo compilan ese working tree tal cual, sin candidato
   nuevo).** Sucesora de TASK-317 (Done; su nota R14 ya apunta aquí; no
   se reabre). Dependencias consumidas: identidad de candidato
   (TASK-520) y certificación sobre bytes (TASK-524, §11 — certifica el
   candidato Linux de Ubuntu 24.04/glibc 2.39 según TASK-521 y **no**
   transfiere evidencia a macOS/Windows; ninguna plataforma se marca
   verificada por analogía). Host de sondeo: Linux x86_64 (Bazzite 45,
   glibc 2.44), rustc 1.99.0 (stable). «Compilado» y «arrancado» se
   registran por separado; «check» (type-check sin link) nunca cuenta
   como compilación de binario.

   | Plataforma | Compilado | Arrancado | Bloqueo exacto |
   | --- | --- | --- | --- |
   | Windows `x86_64-pc-windows-gnu` | NO (link imposible; check puro PASS) | `NOT_RUN` | Falta mingw-w64 (`dlltool`) y host Windows |
   | Windows `x86_64-pc-windows-msvc` | NO (target ni instalado) | `NOT_RUN` | Falta target rustup + MSVC en host Windows |
   | macOS `aarch64-apple-darwin` | NO (SDK Apple ausente; check puro PASS) | `NOT_RUN` | Falta host macOS con Xcode CLT |
   | macOS `x86_64-apple-darwin` | NO (mismo motivo) | `NOT_RUN` | Falta host macOS con Xcode CLT |

   Infraestructura cruzada caracterizada hoy (sin cambios): std de
   rustup instaladas para `aarch64-apple-darwin`, `x86_64-apple-darwin`
   y `x86_64-pc-windows-gnu` (`rustup target list --installed`);
   `x86_64-pc-windows-msvc` **no** instalada. Sin
   `x86_64-w64-mingw32-gcc`/`-dlltool`, sin wine, sin osxcross ni SDK de
   Apple (el `clang` presente es linuxbrew/Linux). Sin CI remota (`.github/workflows`
   no existe) y ningún pipeline declara stage cruzado: en
   `pipelines/` los únicos `--target` son `wasm-pack --target web` y
   `tsc --target ES2022`. El pipeline de release sigue siendo nativo del
   host (build sin `--target`; empaquetado caza `target/<triple>/release/`
   y sufijo `.exe` vía `RELEASE_TARGET`, `scripts/package-release.sh:129-141`;
   identidad re-verificada hoy: `scripts/test-release-candidate-identity.sh`
   → `identity-test: PASS=41 FAIL=0`, que cubre layouts `RELEASE_TARGET`
   musl/aarch64-linux; el stub `.exe` queda registrado en la auditoría
   2026-12-24 de arriba). Sin firma en ningún script (ni `codesign`/
   `notarytool` para macOS ni `osslsigncode` para Windows): un binario
   de estas plataformas nacería sin firmar (Gatekeeper/SmartScreen) y
   **nada se ha firmado en esta tarea**.

   Intentos ejecutados (literales; builds bajo `bld rust` sobre el
   working tree sucio declarado):

   ```text
   $ bld rust cargo check --target aarch64-apple-darwin -p editor-model -p editor-protocol --locked
       Finished `dev` profile target(s) in 25.49s   (DARWIN_CHECK_EXIT=0)
   $ bld rust cargo check --target x86_64-pc-windows-gnu -p editor-model -p editor-protocol --locked
       Finished `dev` profile target(s) in 24.04s   (WIN_CHECK_EXIT=0)
   $ bld rust cargo build --target x86_64-pc-windows-gnu -p ai-proxy --locked
   error: error calling dlltool 'x86_64-w64-mingw32-dlltool': No such file or directory (os error 2)
   error: could not compile `parking_lot_core` (lib) due to 1 previous error
   EXIT=101
   $ bld rust cargo build --target aarch64-apple-darwin -p ai-proxy --locked
   cargo:warning=cc: error: unrecognized command-line option '-mmacosx-version-min=11.0'
   cargo:warning=cc: error: unrecognized command-line option '-arch'
     error occurred in cc-rs: command did not execute successfully ... "-arch" "arm64" ... ring-0.17.14/.../curve25519.c
   EXIT=101
   ```

   Es decir: el type-check cruzado de los crates puros pasa en ambos
   targets, pero el link de binario es imposible hoy en los dos (mingw
   ausente; `cc` de Linux sin SDK Apple) y el arranque ni siquiera se
   intentó: `NOT_RUN` en macOS y Windows, sin candidato
   `*-darwin`/`*-windows-*` producido ni promocionado. Prioridad entre
   plataformas (`TASK-531` AC#1): el repo no contiene fuente de demanda
   (usuarios/runner autorizado) que ordene macOS frente a Windows; se
   deja documentado el desbloqueo de cada una y la primera ejecutada
   será la del runner que el operador autorice, sin afirmar afinidad
   no registrada.

   Bloqueos exactos y paso que los desbloquea, por plataforma:

   - **Windows gnu — compilar:** falta el toolchain mingw-w64.
     Desbloqueo: instalar `mingw64-gcc`/`mingw64-binutils` (Fedora/
     Bazzite) o `gcc-mingw-w64-x86-64` (Debian/Ubuntu) y repetir
     `bld rust cargo build --target x86_64-pc-windows-gnu -p ai-proxy -p editor-application -p examples-bevy-harness --locked`.
   - **Windows gnu — empaquetar/smoke:** `package-release.sh` ya
     resuelve layout cruzado + `.exe`; pero
     `scripts/verify-release-candidate.sh:203+` ejecuta nombres sin
     `.exe` con `timeout` GNU, así que en Windows ni localizaría los
     binarios. Desbloqueo: sufijo `.exe` derivado del target del
     manifiesto en el verificador (mismo patrón que el empaquetador) y
     corrida del pipeline nativo en host Windows con Git Bash/MSYS2 —
     instalación, smoke de consumidores, rutas con espacios y
     desinstalación allí (AC#2 de TASK-531, hoy entero `NOT_RUN`).
   - **Windows gnu — resolución de hermanos `.exe` (consumo):** tres
     huecos nombrados. (1) `resolve_mcp_server` en
     `crates/editor-application/src/bin/editor-code-mode.rs:648` hace
     `dir.join("editor-mcp-server")` sin `std::env::consts::EXE_SUFFIX`:
     en Windows `sibling.exists()` sería falso y caería al fallback
     PATH desnudo. (2) El SDK TS (`frontend/src/sdk/installed.ts`,
     `cli-transport.ts`) no tiene manejo `win32`/`.exe` al spawnear
     hermanos. (3) `scripts/install-user.sh` tampoco. Desbloqueo: sufijo
     `EXE_SUFFIX` en (1) y equivalente en (2)/(3); no aplicado aquí —
     `editor-code-mode.rs` trae 64 líneas sin commitear de otra sesión
     y esta tarea no stagea trabajo ajeno; queda como fix exacto para
     el dueño del fichero.
   - **Windows msvc:** ni siquiera está el target en rustup. Desbloqueo:
     host Windows con Visual Studio Build Tools (MSVC) +
     `rustup target add x86_64-pc-windows-msvc` + pipeline/smoke nativos allí.
   - **macOS (ambas arquitecturas) — compilar:** cross desde Linux
     exigiría osxcross + SDK de Apple, cuyo uso está limitado por
     licencia de Apple al hardware Apple; no cableado en el repo.
     Desbloqueo: host macOS (Apple Silicon para `aarch64-apple-darwin`)
     con Xcode Command Line Tools, GNU tar/coreutils (el empaquetador
     usa `--sort=name --owner=0` y `sha256sum`; el verificador, `timeout`)
     y pipeline nativo allí:
     `bld rust pipelinek run pipelines/release/release.pipeline.kts`
     (build del host, sin `--target`), smoke en ese host (instalación,
     binarios hermanos, rutas con espacios, desinstalación) y, si se
     quiere distribuir sin fricción, `codesign` + notarización — paso
     hoy inexistente en los scripts y `NOT_RUN`.
   - **Formato:** se mantiene `.tar.gz` por plataforma si se produce
     (sin ZIP añadido); evidencia de apertura en cada host real:
     `NOT_RUN`.

   Lo no verificado en esta actualización: todo arranque nativo
   macOS/Windows (instalación, consumo, desinstalación — AC#2), la
   compilación enlazada de los 8 binarios en ambos targets, la firma/
   notarización, y cualquier candidato de esas plataformas (ninguno
   existe en `dist/candidates/`). La tabla de §10.7 mantiene por tanto
   `FUERA — NOT_RUN` en las cuatro filas no-Linux y la release
   publicada no cambia.
8. **SBOM/firma** (TASK-318): SBOM CycloneDX ya generado desde el árbol
   del tag `v0.110.12` (§7), pendiente de subida como asset por el
   supervisor; firma Sigstore rechazada con motivo exacto (§7) hasta
   que el operador decida su identidad OIDC y firme interactivamente.
   Ninguno se simula.
9. **Source archives de GitHub** (TASK-319, aplicado): `.gitattributes`
   con `export-ignore` poda el ZIP/tar.gz automático por tag sin tocar
   clones, web ni historial. Decisión ruta a ruta y verificación en
   §10.9 abajo.

### 10.9 Política de source archives (TASK-319, aplicado)

GitHub genera por tag los enlaces «Source code (zip/tar.gz)» desde todo el
árbol versionado; no existe ajuste para ocultarlos. `.gitattributes` con
`export-ignore` poda su contenido en tags futuros sin desversionar nada:
clones, web e historial conservan el árbol completo; solo `git archive`
omite las rutas marcadas. Nunca se excluyen runtime, licencias, wrappers
ni scripts requeridos por los paquetes o por los consumidores del archivo
fuente. Contraste previo: ningún consumidor de `git archive` lee las rutas
excluidas (abajo), y todo lo que leen permanece, verificado por presencia
y por SBOM regenerado.

**Excluidas (HEAD `2bd2d3f`: 2077 → 1476 ficheros en el archivo; −602):**

| Ruta | Ficheros | Justificación |
| --- | --- | --- |
| `backlog/` | 335 (323 tasks, 11 milestones, `config.yml`) | Historia de gestión (tareas/hitos), no código ni runtime. Ningún pipeline, tool, script, crate ni fuente frontend lee `backlog/` (grep verificado) |
| `docs/sddk/**/verify-report.md` (44), `verification-report.md` (3), `verify-findings.json` (4) | 51 | Artefactos de verificación por ciclo SDDK (evidencia de sesión). `tools/docs-check` no lee `docs/sddk/`; el código solo cita specs en comentarios |
| `docs/sddk/**/explore-report.md` | 42 | Informes de la fase explore por ciclo; sustituidos por proposal/spec del mismo ciclo |
| `docs/sddk/**/archive-report.md` (22), `archive-manifest.md` (24) | 46 | Cierre/archivo de ciclo SDDK (evidencia, no diseño vivo) |
| `docs/sddk/**/implementation-receipt.md` (28), `merge-receipt.*` (20), `release-receipt.*` (22), `release-report.md` (6) | 76 | Receipts de implementación/merge/release por ciclo (atestación de sesión) |
| `docs/sddk/**/handoff.md` (15), `HANDOFF-*` (11), `handoff-*` (1) | 27 | Handoffs entre sesiones/ciclos (p. ej. `HANDOFF-2026-09-08-*.md`) |
| `docs/sddk/**/debt-report.*` (17), `apply-progress.json` (6), `gate-evidence.*.json` (2) | 25 | Estado generado por ciclo (deuda/progreso/evidencia de gates) |

**Rechazadas tras contraste (permanecen en el archivo):**

- `cycles/` (raíz): gitignored (`.gitignore:40`), 0 ficheros tracked; ya
  ausente de todo `git archive`. Ídem `frontend/src/wasm/` (salida
  wasm-pack, gitignored, 0 tracked).
- Configs Playwright (15): TASK-297 ya consolidó 70 → 15 por cohorte.
  Contraste una a una: las 15 están cableadas en
  `pipelines/ci/full.pipeline.kts` (fake, smoke, domain, full, a11y,
  persistence, cohort-wide, cohort-800, cohort-tasks, task42, task269,
  `tests/task30`, `tests/task36`; `task42`/`task269`/`task30`/`task36`
  conservadas a propósito según `tools/pipeline-inventory/budget-baseline.json`)
  y `pipelines/maintenance/performance.pipeline.kts` (performance);
  0 huérfanas. Excluirlas rompería la cohorte e2e.
- `scripts/` (7, ninguno desechable): `agent-journey.sh`,
  `agent-journey-mcp.py` y `generate-parity-matrix.py` ejecutan la jornada
  limpia de `docs/agentic-delivery.md`; `generate-sbom.mjs` es el
  procedimiento §7; `generate-webmcp-catalog.py` alimenta el inventario de
  `editor-protocol` y los servicios WebMCP frontend;
  `package-release.sh` y `verify-release-candidate.sh` son etapas de
  `pipelines/release/release.pipeline.kts`.
- `tools/r13-benchmark.sh`, `tools/r2-benchmark.sh`,
  `tools/task206-benchmark.sh`: comandos de reproducción citados en los
  docs de aceptación; excluirlos huérfanaría esas referencias.
- `docs/adr/`, `docs/specs/`, `docs/roadmaps/`, `docs/architecture/`,
  `docs/ROADMAP.md`, `CHANGELOG.md`, `CONTEXT.md`: leídos por
  `tools/docs-check/check.ts` (reglas 1, 2, 6, 7) en la etapa `docs-check`
  de `pipelines/ci/full.pipeline.kts`.
- `docs/sddk/` vivo (132 conservados: `spec.md`, `specification.md`,
  `design.md`, `proposal.md`, `tasks.md`): citado por ADR y comentarios de
  código; es el directorio canónico SDDK versionado (política en
  `.gitignore`: debe permanecer tracked; `export-ignore` no lo desversiona,
  pero podar también el diseño vivo rompería esas referencias en el archivo).
  Residuales únicos (`metrics.jsonl`, `shas-update.md`) se quedan.
- Resto de `docs/` (`distribution-plan.md`, `agentic-delivery.md`,
  acceptance/audits, `screenshots/`, `uat/`, `research/`, `tasks/`,
  `testing/`, `spikes/`): documentación viva y enlazada, conteos pequeños.
- `gallery/` (leído por `crates/editor-application/tests/gallery_corpus.rs`),
  `kits/` y `examples/` (jornada limpia y smoke `play-scene`), `tests/`
  raíz (fixtures de importadores), `crates/`, `frontend/`, `pipelines/`,
  `tools/wasm-build` (hash sobre `Cargo.toml` raíz + `.cargo/config.toml` +
  `crates/*/Cargo.toml` + `frontend/package.json`), `.cargo/`, licencias y
  lockfiles: entradas reales de build/test/release. Se quedan.

**Consumidores de `git archive` contrastados (grep en todo el árbol):**

1. `scripts/generate-sbom.mjs` (§7): desde la extracción lee solo el grafo
   cargo vía `cargo metadata` (`Cargo.toml` raíz + `crates/*/Cargo.toml` +
   `Cargo.lock`) y `frontend/package-lock.json`. Nada de lo excluido es
   entrada.
2. Jornada limpia (`docs/agentic-delivery.md`): `git archive HEAD` →
   `scripts/agent-journey.sh`; entradas: `crates/`, `kits/platformer/`,
   `examples/`, `frontend/` (`tsc`/`node_modules` externos declarados).
   Sin `backlog/` ni evidencia `docs/sddk/`.
3. `pipelines/release/release.pipeline.kts` y `tools/wasm-build`: no usan
   `git archive` (grep: solo el comentario sobre `archiveArtifacts`); leen
   el árbol de trabajo (manifiestos, `frontend/package.json` +
   `package-lock.json`, `.cargo/config.toml`, `LICENSE-*`). Sin impacto;
   sus entradas permanecen en el archivo para quien construya desde él.

**Verificación ejecutada (base `2bd2d3f` + árbol candidato vía
`git write-tree` en worktree temporal):** `git archive HEAD`: 2077
ficheros; con `.gitattributes`: 1476 (−602: `backlog/` 335 + evidencia
`docs/sddk/` 267; único añadido: `.gitattributes`). Presencia asertada en
el archivo candidato de `Cargo.lock`, los 9 `crates/*/Cargo.toml`,
`frontend/package.json` y `package-lock.json` (los consumen SBOM y
`wasm-build`), `LICENSE-MIT`/`LICENSE-APACHE` (copiadas por
`package-release.sh`), los 7 `scripts/`, las 5 `pipelines/`, los 3
`tools/wasm-build/`, las 15 configs Playwright, `kits/platformer/`,
`examples/` (incl. `forest-adventure`, copiado por
`verify-release-candidate.sh`), `gallery/*.gallery.json`, entradas de
`docs-check` y specs SDDK vivas. SBOM regenerado desde la extracción base
y desde la candidata con igual `--commit`/`--version`: 658 componentes
cargo + 405 npm = 1063 y 658 dependencias en ambos; JSON idéntico salvo
`metadata.timestamp` (531757 bytes en ambos). El cambio no afecta al SBOM
porque sus únicas entradas (manifiestos, `Cargo.lock`,
`frontend/package-lock.json`) quedan dentro.

Referencias: lentes `distribution-first-release` (product-discovery,
registry-contracts, publishing-pipelinek, package-composition,
consumer-verification, integrity-provenance); `tools/wasm-build/README.md`
(oráculo TASK-243); `frontend/src/sdk/README.md` (contrato SDK TASK-174);
manifiestos `crates/*/Cargo.toml` y `frontend/package.json` leídos en la
revisión candidata.

## 11. Certificación de bytes distribuidos (TASK-524 / DIST-05)

`scripts/certify-candidate.sh <candidate-dir>` certifica **los bytes del
candidato** (no el árbol de desarrollo): valida identidad con el verificador
de TASK-520 antes de extraer nada, extrae solo los artefactos declarados en
`CANDIDATE-MANIFEST.json` a un temporal fuera del checkout y camina
recorridos reales de consumidor sobre esos bytes. Etapa
`consumer-certification` en `pipelines/release/release.pipeline.kts`.
Informe: `dist/certifications/<candidate-id>/CERTIFICATION.json` + `logs/`
(gitignored; el directorio del candidato nunca se toca, TASK-520 rechaza
ficheros no declarados). Salida: `0` todo PASS, `3` NOT_RUN sin FAIL, `1`
FAIL (convención del repo; NOT_RUN obligatorio bloquea promoción en
TASK-525, nunca se disfraza de PASS).

Superficies: `verify-520` (identidad+smoke), `native-cli` (create/get/
entity-create/entity-rename/entity-get con cadena de revisiones),
`native-sdk` (NDJSON ping/args/runtime en el **mismo** proyecto explícito;
el `get` final del CLI debe observar la mutación del SDK), `native-mcp`
(initialize==protocolo del manifiesto, `tools/call scene.get` con revisión
== revisión final del CLI), `native-doctor`, `native-play` (fixture
versionado `examples/forest-adventure`), `baseline-startup` (re-smoke de
TASK-521), `code-mode-fail-closed`, `code-mode-functional`,
`web-bundle-journey` (journey TASK-522 reutilizado tal cual, apuntado con
`TASK522_BUNDLE_ROOT` al tarball web extraído; sin Vite ni mocks),
`webmcp-real`. Los recorridos nativos corren en el contenedor Ubuntu 24.04
pelado (`--network none`, paquete `ro`, sin compilador ni python3); las
transcripciones crudas se asertan en el host con JSON completo (envelopes y
revisiones, nunca grep ni solo exit 0).

**Candidato certificado (ejecución 2026-12-27, dos pasadas completas
idénticas):** `0.110.13-74f59f605983-x86_64-unknown-linux-gnu` (commit
`74f59f605983582aca086e5722546925ff94fed7`, tree
`8232d45e8c63fb7258b8866787b2055a1905a76e`), artefactos
native `f0d793f00435…` (110165191 B) y web `301227959b67…` (13522073 B)
según su manifiesto. PASS: verify-520 (18/0/1 SKIP), native-cli (revisiones
`7b6aca95…→9ba5148b…`, count 2 tras SDK), native-sdk (launch `runtime-1`,
step 3 ticks `player_x=60.0`), native-mcp (78 tools, revisión === CLI),
native-doctor, native-play (`RESULT outcome=win`), baseline-startup (8/8
glibc 2.39), code-mode-fail-closed (exit 9 `provider_unavailable`, programa
no ejecutado en host), web-bundle-journey (`1 passed (23.9s)`, 4 capturas
en `logs/web-shots/`). NOT_RUN nombrados: `code-mode-functional` (sin
proveedor OpenSandbox autorizado configurado en este host; jamás reintentado
en host) y `webmcp-real` (sondeo en Chromium headless empaquetado:
`document.modelContext` ausente; ida/vuelta GUI-agente no falsificada).
Resultado global: `NOT_RUN` (exit 3).

Declaración honesta: el candidato certificado es `dirty-declared` y
`tag_points_at_head=false` (tag `v0.110.13` en `c1ed3a3f…`): sus bytes son
atribuibles por manifiesto+parche hasheado, pero **no es promocionable** a
release (gate de TASK-525/DIST-06). No se construyó un candidato nuevo en
esta sesión: el árbol contenía ~160 ficheros modificados sin commitear de
otra sesión (código y frontend incluidos), así que `build-baseline +
package` habría certificado trabajo ajeno sin commitear; un candidato limpio
exige worktree limpio y mover el tag pertenece a promoción (DIST-05 no lo
toca). Pipeline de release completo sobre revisión consolidada: NOT_RUN
aquí (el certificador se ejecutó standalone contra el candidato, que es su
contrato).

## 12. Promoción a release verificable (TASK-525 / DIST-06)

Caracterización del paso previo: entre el candidato verificado (§8) y la
publicación (§9) no había ningún mecanismo ejecutable. §9 eran cuatro
comandos manuales del supervisor (`git tag`, `gh release create`, …) sin
gate alguno: nada recomputaba los hashes en el momento de publicar, nada
ligaba la certificación de §11 con los bytes concretos del candidato, y
el dato `tag_points_at_head` que TASK-520 registraba en el manifiesto
«como dato de promoción (DIST-06)» no tenía consumidor. El certificador
de §11 sí nombraba a TASK-525 como quien bloquea la promoción ante un
`NOT_RUN` obligatorio, pero ese bloqueo no existía como código.

Mecanismo: `scripts/promote-release.sh <candidate-dir> --channel
stable|beta [--cert F] [--sbom F --sbom-scope T] [--out-root D]` consume
el candidato de TASK-520 y la certificación de TASK-524 y produce un
directorio de release local **sin reconstruir nada**: copias exactas de
los ficheros declarados del candidato, `sbom.cdx.json` (si se pasa
`--sbom`, copiado con ese nombre fijo y alcance declarado obligatorio),
y `RELEASE-MANIFEST.json` con la identidad completa (versión/commit/
tree, lista exacta de assets con SHA-256 y bytes, lockfiles y protocolo
del manifiesto, digest de la certificación consumida con su veredicto
recomputado por superficie, alcance del SBOM, bloqueos para stable y
pasos de publicación nombrados). Destino por canal:
`dist/releases/<channel>/<candidate-id>/` (un draft beta nunca bloquea
una promoción stable posterior de los mismos bytes). Etapa
`release-promotion` en `pipelines/release/release.pipeline.kts`: genera
el SBOM desde `git archive HEAD` (§7) y promueve el draft beta tras la
certificación; un FAIL de certificación rechaza y tumba la etapa.

Gates (todos recomputados en el momento de promover; un tamper en
cualquier byte rechaza antes de copiar nada):

| Gate | `stable` | `beta` (opt-in explícito) |
| --- | --- | --- |
| Identidad TASK-520 (hashes, `SHA256SUMS` exacto, sin ficheros no declarados, `BUILD-INFO`, parche dirty) | Exige PASS | Exige PASS |
| Ligadura con certificación: `candidate_id`, campos de identidad repetidos y digests de artefactos == manifiesto; sin superficies FAIL; resultado declarado == recomputado | Exige PASS | Exige PASS |
| `tree_state=clean` (AC#1) | Exige PASS | Bloqueo registrado |
| `planned_tag=v<versión>` y `tag_points_at_head=true` ya registrado en el manifiesto (AC#2) | Exige PASS | Bloqueo registrado |
| Certificación sin superficies `NOT_RUN` | Exige PASS | Bloqueo registrado por superficie |
| SBOM CycloneDX presente con alcance declarado (AC#1) | Exige PASS | Bloqueo registrado si falta |
| Destino libre o idéntico | Idempotente si es idéntico; rechaza si difiere (AC#4: la release anterior se preserva) | Igual |

El canal es obligatorio (sin default). Beta nunca renombra ni
re-identifica: mismo `candidate_id` y mismos digests que el candidato
certificado; solo cambia el directorio y el `channel` del
`RELEASE-MANIFEST` (AC#2). Promover no crea, mueve ni reutiliza tags,
no toca remotes y no publica: la promoción es un hecho **local**.

Frontera de autorización (acto externo, NO ejecutado por este mecanismo
ni en esta sesión; requiere autorización del operador y lo ejecuta el
supervisor):

1. Tag: solo si `v<versión>` **no existe**, crear el tag nuevo en el
   commit del candidato y publicar ese tag nuevo. Jamás mover un tag
   existente.
2. Draft: `gh release create v<X> --draft` subiendo exactamente los
   assets del `RELEASE-MANIFEST.json` promovido (nunca un glob).
3. Publicación: desmarcar el draft **solo tras autorización explícita**
   del operador.
4. Verificación remota (AC#4): descargar los assets públicos a un
   directorio limpio, reconstruir el directorio de candidato (tarballs
   + `SHA256SUMS` + `CANDIDATE-MANIFEST.json`, sin los ficheros de
   nivel release) y re-ejecutar `sha256sum -c SHA256SUMS` +
   `scripts/verify-release-candidate.sh`; preservar la release anterior
   y mantener la tabla de plataformas `NOT_RUN` de §10.7 sin cambios.
5. Firma/inmutabilidad: `NOT_RUN` declarado. No hay identidad de
   firmante ni política configuradas en este repo (TASK-318: Sigstore
   pendiente de la decisión OIDC del operador); los digests de
   `SHA256SUMS`/`RELEASE-MANIFEST.json` son checksums de integridad,
   **no** una firma ni una attestation, y nunca se presentan como tal.
   Si el registro ofrece inmutabilidad/attestation y el operador la
   autoriza, se habilita en el paso 3 y se registra su referencia aquí.

Consecuencia para el candidato certificado actual
(`0.110.13-74f59f605983-x86_64-unknown-linux-gnu`, §11): su promoción
stable es imposible sin violar AC#2 — el tag `v0.110.13` ya existe,
local y remoto, apuntando al commit `c1ed3a3f…` (objeto anotado
`253c44db…` en el remoto), distinto del commit del candidato
`74f59f6…`, y moverlo reescribiría un tag publicado. Sumados a
`tree_state=dirty-declared` y a las dos superficies `NOT_RUN`
(`code-mode-functional`, `webmcp-real`), los tres bloqueos son
estructurales: una release stable 0.110.13 exigiría bump de SemVer y
un candidato limpio nuevo (decisión del supervisor, fuera de este
alcance). Lo que sí produce el mecanismo sobre estos bytes es el draft
beta local con los tres bloqueos registrados.

Evidencia ejecutada (2026-12-27):

- Fixture de juguete (`scripts/test-promote-release.sh`, candidato
  sintético con el esquema real de TASK-520, sin compilación Rust):
  `test-promote-release: PASS=41 FAIL=0` — stable promueve con digests
  idénticos (`sha256sum -c` en destino), re-promoción idempotente,
  tamper de tarball rechazado en `identity-artifacts-hash`, certificación
  ajena rechazada en `cert-candidate-binding`, dirty/tag/`NOT_RUN`/sin
  SBOM rechazan stable nombrando el bloqueo y promueven beta con el
  mismo contenido, FAIL rechaza hasta beta, destino distinto se
  preserva, canal obligatorio, y el script no invoca git/gh/red
  (sin `subprocess`).
- Copia del candidato real en temporal fuera del checkout
  (`/tmp/task525-verify-WhOg2A/candidate-copy`, copia byte a byte):
  identidad completa en verde y ligadura con la certificación de §11 en
  verde (`cert-candidate-binding PASS`: los bytes certificados son los
  bytes presentes); stable **rechazado** (exit 1) con exactamente tres
  bloqueos: `gate-tree-clean` (`dirty-declared`), `gate-tag-at-commit`
  (`v0.110.13` en `c1ed3a3f…` ≠ `74f59f6…`) y `gate-cert-notrun`
  (`code-mode-functional,webmcp-real`). Beta **promocionado** (exit 0,
  7 assets) en `releases/beta/0.110.13-74f59f605983-…` con los tres
  bloqueos en su `RELEASE-MANIFEST.json`; `sha256sum -c SHA256SUMS` en
  destino coincide (`f0d793f0…` nativo, `30122795…` web == manifiesto) y
  el `sbom.cdx.json` incluido es el generado desde
  `git archive 74f59f6…` (1068 componentes: 662 cargo + 406 npm,
  sha256 `a6e0c8c6…`; sus lockfiles se verificaron iguales a los del
  manifiesto antes de generar — alcance declarado en el propio
  manifiesto de release, sin cubrir ediciones del `dirty.patch` más
  allá de los lockfiles). Byte añadido a la copia → rechazado en
  `identity-artifacts-hash` sin destino. Re-promoción beta →
  `result=IDEMPOTENT` sin tocar el destino. El repositorio no recibió
  ningún `dist/releases/` en estas pruebas (fuera de los runs con
  `--out-root` temporal, el intento stable rechazado no creó destino).
- Pipeline: `pipelinek validate` sobre el fichero modificado reporta
  los mismos 3 errores preexistentes que sobre `HEAD` (etapa
  `consumer-certification` de TASK-524, `\$ec`); la etapa
  `release-promotion` no añade ninguno. El shell de la etapa se simuló
  tal cual (extracción de versión, SBOM desde archivo de `HEAD`,
  promoción beta) contra la copia real: `result=PROMOTED`. Ejecución
  completa del pipeline de release: `NOT_RUN` (exige builds pesados y
  árbol limpio; en esta sesión el árbol está sucio por otra sesión).

## 13. Instalación de usuario en un único recorrido (TASK-526 / DIST-07)

El recorrido manual de TASK-313 exigía descargar por separado dos
tarballs y `SHA256SUMS`, verificar a mano, extraer en el directorio de
descarga, exportar `PATH` en cada shell, servir la web con un servidor
estático elegido por el usuario (puerto recordado a mano) y desinstalar
borrando directorios sin registro de lo instalado. Se conserva como
ruta manual, pero el recorrido recomendado es ahora único y sin
privilegios (sin `sudo`, sin rutas del sistema, sin toolchain de
desarrollo):

```sh
scripts/install-user.sh <candidate-dir>   # candidato TASK-520 o dir descargado de la release
bevy2d open        # bundle web propio en http://127.0.0.1:8000 (loopback)
bevy2d version --json
bevy2d doctor
bevy2d uninstall   # solo ficheros propios del receipt
```

Contrato de la instalación:

- **Verificación previa**: `sha256sum -c SHA256SUMS` y hashes de cada
  artefacto del `CANDIDATE-MANIFEST.json` contra los bytes; un
  candidato manipulado no instala nada. Directorio explícito siempre
  (sin glob que elija el primer candidato).
- **Destino XDG** (`--data-home`/`--bin-dir` para pruebas): payload
  versionado en `${XDG_DATA_HOME:-~/.local/share}/bevy2d-editor/`
  (`versions/<candidate-id>/`, enlace `current`), comandos enlazados
  en `${XDG_BIN_HOME:-~/.local/bin}/` (los ocho binarios + `bevy2d`;
  se niega a sobrescribir ficheros ajenos) y entrada `.desktop`
  (`--no-desktop` la omite). Nunca edita rc de shell: si el bin dir no
  está en `PATH`, imprime la línea `export` a añadir.
- **Receipt** (`receipt.json`, atómico vía temporal + rename):
  versión/commit/tree/candidate/target y digests de artefactos y
  binarios copiados del manifiesto — nunca texto a mano — más
  `owner` (usuario/uid/home) y rutas/ficheros instalados.
  `bevy2d version [--json]` lee siempre el receipt.
- **Idempotencia**: reinstalar el mismo candidato refresca el payload
  sin duplicar enlaces ni versiones; instalar otro candidato es una
  **actualización explícita** (sección 14): conserva la generación
  anterior para `bevy2d rollback` y solo poda las generaciones más
  viejas que la retenida. Nada se arranca al instalar
  (ni `ai-proxy` ni MCP); los ocho comandos mantienen su interfaz. La
  clave `OPENAI_API_KEY` del proxy opcional vive solo en el entorno
  del usuario: nunca en el bundle, el receipt ni config generada.
- **`bevy2d open`**: sirve el bundle instalado con el contrato de
  TASK-522 (`serve-bundle.mjs` vendorizado en el payload: MIME wasm
  correcto, ausentes = 404 real, sin fallback HTML para ficheros),
  solo loopback, origen/puerto estables por defecto
  (`127.0.0.1:8000`). Puerto ocupado ⇒ error explícito (exit 3) sin
  cambiar de origen en silencio (`--port` para elegir otro). Abre el
  navegador con `xdg-open` salvo `--no-browser`. Requiere `node` solo
  para servir; instalar no lo exige.
- **Desinstalación**: guiada por el receipt; borra únicamente los
  enlaces del bin dir que apuntan dentro del app dir, el payload, el
  `.desktop` y el receipt. Ficheros ajenos en esos directorios se
  preservan (probado). Idempotente.
- **Diagnóstico**: `bevy2d doctor` comprueba receipt/owner, payload
  `current`, presencia y sha256 de los ocho binarios contra el
  receipt, bundle web, `serve-bundle.mjs`, `node` y enlaces.

Evidencia (`scripts/test-install-user.sh`, candidato baseline
`0.110.13-74f59f605983-x86_64-unknown-linux-gnu`, `HOME`/`XDG`
temporales fuera del checkout, `PATH` sin cargo/rustc, puerto 531xx):
`TEST-INSTALL-USER result=PASS pass=34 fail=0` — candidato manipulado
rechazado sin instalar, instalación + receipt == manifiesto, enlaces
×9, `version`/`doctor`/binario instalados, apertura servida
(WASM `application/wasm`, ausente 404), puerto ocupado rechazado con
origen intacto, reinstalación idempotente (1 versión), actualización a
otro candidato conmutando el receipt y reteniendo el payload anterior
para rollback (sección 14),
desinstalación limpia preservando un fichero ajeno y segunda
desinstalación sin efecto. No verificado: apertura del navegador gráfico vía `xdg-open`
(sin escritorio en el entorno de prueba; se ejerce con
`--no-browser`) ni ejercicio del editor en GUI sobre el origen
instalado (la cobertura GUI del bundle es la de TASK-522); el puerto
`5173` compartido no se tocó.

## 14. Actualización explícita de usuario y rollback (TASK-530 / DIST-11)

Solo para instalaciones gestionadas por el instalador propio
(`manager=bevy2d-installer` en el receipt). Nunca silenciosa, nunca
en segundo plano, nunca de red: el usuario nombra un dir local
(candidato TASK-520 o release promovida TASK-525) y ese pin es la
autorización. Sin updater universal ni auto-update.

```sh
bevy2d update <candidate-or-release-dir>  # explícito; o scripts/install-user.sh <dir>
bevy2d rollback                           # vuelve a la generación retenida
bevy2d version                            # muestra previous= si hay retenida
```

Flujo de la actualización:

1. **Guardas previas sin tocar nada**: receipt propio (owner ==
   usuario actual; `manager` externo ⇒ solo diagnóstico vía
   `doctor`/`version`, con remisión al gestor externo, AC#3),
   sesión activa (`bevy2d open` sirviendo `current/`) ⇒ rechazo
   nombrado, y — si el dir es una release promovida — binding de
   `RELEASE-MANIFEST.json` contra `CANDIDATE-MANIFEST.json`
   (identidad + digest de cada asset recomputado + veredicto de
   certificación != FAIL) verificado **antes** de conmutar. La
   firma sigue `NOT_RUN` (sin política de firmante en el repo,
   TASK-318/525): los digests son integridad, no firma; el receipt
   guarda `channel` y `release_manifest.sha256`.
2. **Staging + retención**: el payload nuevo se monta en staging;
   el receipt saliente se archiva en `previous.json` y su payload
   **no se poda**. Solo se podan generaciones anteriores a la
   retenida, y solo tras superar el paso 3.
3. **Puerta de doctor**: se ejecuta el `doctor` del payload nuevo;
   fallos de integridad (`current`, `binaries-present`,
   `binaries-sha256`, `agent-binary-version`) rechazan la
   actualización con **rollback automático** a la generación
   retenida (payload conservado, nunca reconstruido) y salida ≠ 0.
   Un `node` ausente es aviso de entorno para `open`, no defecto
   del payload: nunca dispara rollback (instalar no exige node,
   TASK-526). En instalación fresca la puerta retira lo recién
   instalado; en reinstalación del mismo candidato el fallo se
   nombra sin conmutar generaciones.
4. **Rollback manual** (`bevy2d rollback`): intercambia
   `receipt.json` ↔ `previous.json`, apunta `current` y los nueve
   enlaces a la generación retenida y corre `doctor` completo. Es
   simétrico (repetirlo rehace). Sin generación retenida o con el
   payload ausente: rechazo nombrado, nada reconstruido.

Los datos del usuario no se tocan nunca: el proyecto vive en OPFS
del navegador (TASK-523) y el rollback es solo de binarios/payload;
no hay datos en disco que revertir ni compatibilidad de esquema que
cruzar en el app dir. `bevy2d doctor` añade checks `manager` y
`previous-payload`; `version` muestra la generación retenida.

Evidencia (`scripts/test-update-rollback.sh`, promoción beta local
real del candidato A vía TASK-525, `HOME`/`XDG` temporales, puerto
531xx): `TEST-UPDATE-ROLLBACK result=PASS pass=75 fail=0` — update
sin instalación nombrado, instalación A, update al pin promovido
(idempotente, canal registrado), update A→B (doctor PASS, anterior
retenida), sesión activa rechaza update y rollback sin conmutar,
rollback B→A con bytes idénticos a los instalados, candidato
consistente en hashes pero con `--version` manipulado rechazado por
la puerta con rollback automático, dir promovido con binding roto
rechazado antes de conmutar, receipt con gestor externo solo
-diagnóstico, y desinstalación que retira todas las generaciones.
`scripts/test-install-user.sh` sigue PASS (35) con la nueva
retención. No verificado: descarga de red (fuera de alcance: pin
local explícito; publicar sigue exigiendo autorización del operador,
TASK-525), firma criptográfica (NOT_RUN heredado) y ejercicio GUI
del editor actualizado en navegador gráfico.

## 15. Gestores nativos: evaluación condicionada a demanda (TASK-532 / DIST-13, draft)

**Decisión: no adoptar todavía ningún gestor nativo.** Esta sección es
la evaluación del draft DIST-13 («cuando haya usuarios que pidan
actualización mediante gestor, probar una receta…; apuntar a los
mismos bytes firmados, no recompilar»), no un compromiso de mantener
paquetes. No se crea ningún paquete ni receta, y no se toca la
instalación de usuarios existente (§13/§14).

### Evidencia de demanda: ausencia literal en el repo

Búsqueda ejecutada el 2026-12-27 sobre el repo y sobre GitHub
(solo lectura):

- **GitHub Issues**: `gh issue list --state all` devuelve 6 issues en
  total (cerrados #132, #130, #92, #15, #14; abierto #19, un panic de
  `SystemTime::now()` en wasm32). Ninguno trata de instalación por
  gestor. `gh search issues` con términos `homebrew OR winget OR deb
  OR rpm OR flatpak OR package manager OR gestor` → `[]` (sin
  resultados).
- **Repo**: grep de `Homebrew|winget|Flatpak|AppImage|Chocolatey|
  Scoop|.deb|.rpm|AUR|brew install` solo alcanza a las propias
  propuestas DIST-11 (TASK-530) y DIST-13 (TASK-532) en `backlog/`;
  el resto son falsos positivos ajenos («snap-to-grid»). No existe
  `packaging/`, ni ningún `.deb`/`.rpm`/`PKGBUILD`/manifest de
  winget/flatpak en el árbol, ni script de
  empaquetado nativo en `scripts/` (el inventario de §13/§14 —
  `package-release.sh`, `install-user.sh` y sus tests — es tarball +
  XDG, no gestor del sistema).
- **Este plan**: la tabla de canales de §5 solo declara GitHub
  Releases (confirmado), crates.io (blocked) y npm (excluido); OCI
  «no existe». Ningún gestor nativo tiene hoy canal, receta ni
  mantenedor.

Es decir: la demanda que DIST-13 pone como condición («cuando haya
usuarios que pidan…») no está acreditada por ninguna evidencia en el
repo. La nota de TASK-532 ya lo registraba («sin demanda acreditada
en el repo (sin issues/usuarios de gestores/OCI/escritorio/crates/
nightly)»); esta búsqueda lo confirma con método reproducible.

### Encaje con lo ya entregado (TASK-520 / 521 / 526 / 530)

| Gestor candidato | ¿Bytes existen hoy? | Encaje con 520/521/526 | Coste si se adoptara |
| --- | --- | --- | --- |
| DEB (Debian/Ubuntu) | Sí: nativo Linux x86_64 de la baseline TASK-521 (§2.4) | El único que encaja hoy: la baseline Ubuntu 24.04/glibc 2.39 es su plataforma; el `.deb` se construiría **re-empaquetando los mismos bytes** del candidato TASK-520 (manifiesto con SHA-256 por artefacto/binario), nunca recompilando | PoC install/update/uninstall + ownership en contenedor limpio: ~1–2 días tras el desbloqueo; recurrente por release: re-empaquetar + smoke en la baseline (~decenas de minutos si se automatiza en el pipeline). Sigue pendiente hosting del `.deb` (asset o repo) |
| RPM (Fedora/RHEL) | Parcial: mismos binarios, pero baseline RPM **no establecida** (`NOT_RUN`: glibc de Fedora/RHEL no verificada) | Exigiría una segunda baseline equivalente a §2.4 antes de afirmar nada; hoy sería declarar compatibilidad sin probar | La PoC de DEB + fijar y verificar una baseline RPM (build + smoke en contenedor de esa distro); no simultanear con DEB sin demanda propia |
| Homebrew (macOS) | **No**: `aarch64/x86_64-apple-darwin` son `NOT_RUN` (§10.7, TASK-531 abierto) | Sin artefacto macOS construido/smokeado no hay nada que empaquetar; la fórmula apuntaría a bytes inexistentes | Bloqueado hasta cerrar TASK-531 con host macOS real; después, fórmula + tap + smoke por release y revisión de la tap de terceros si se publica ahí |
| WinGet (Windows) | **No**: `x86_64-pc-windows-gnu/msvc` son `NOT_RUN` (§10.7, TASK-531 abierto) | Mismo bloqueo que Homebrew; además el smoke actual asume nombres sin `.exe` (§10.7) | Bloqueado hasta TASK-531; después, manifest de WinGet + submission al repo de Microsoft + smoke por release |
| Flatpak | No aplica | Mal encaje estructural: no hay binario de escritorio (§2.2, excluded) y el producto es CLI + bundle servido en loopback; el sandbox de Flatpak complica servidor loopback, `xdg-open`, resolución de binarios hermanos y `node` para servir (§13) | Descartado salvo que exista una app de escritorio real; no es un coste de receta, es un rediseño de producto |
| AUR (Arch) | Binarios sí (vía `-bin`), receta no | Un `PKGBUILD` de fuente recompilaría (contra DIST-13: «no recompilar»); un `-bin` es viable pero de nicho y con mantenedor extra | Bajo como receta, alto como compromiso: un mantenedor Arch por release; solo con demanda Arch acreditada |

Puntos de apoyo ya existentes que abaratan cualquier adopción futura:

- **TASK-520**: el candidato aislado con `CANDIDATE-MANIFEST.json`
  (rol, target real, bytes, SHA-256 por artefacto y por binario,
  commit/tree, toolchain) es la identidad que una receta debe
  consumir tal cual: el gestor apunta a esos bytes, no a una
  recompilación. La promoción de TASK-525 (§12) ya produce la lista
  exacta de assets con digests.
- **TASK-521**: la baseline fijada (Ubuntu 24.04/glibc 2.39) con
  gate ABI y smoke en contenedor pelado es exactamente el entorno
  donde se probaría un `.deb` (y donde una baseline RPM habría que
  construir de forma equivalente).
- **TASK-526/530**: la instalación propia XDG sin privilegios ya
  contempla al gestor externo: el receipt guarda
  `manager=bevy2d-installer` y, si un receipt declara otro manager,
  `bevy2d update`/`rollback` **no actúan** — solo diagnóstico vía
  `doctor`/`version`, con remisión al gestor externo (§14, AC#3 de
  TASK-530; guarda en `scripts/install-user.sh`). Es la única
  costura necesaria: un producto instalado por un gestor del
  sistema lo gestiona ese gestor (instalación, actualización y
  rollback son suyos); el instalador propio no debe pelear la
  propiedad ni escribir en rutas del sistema.

Prerrequisitos que **faltan** hoy y que DIST-13 presupone
(«mismos bytes firmados»): no hay política de firma en el repo
(firma Sigstore `NOT_RUN`, decisión OIDC del operador pendiente,
TASK-318/§7/§12 — los digests del manifiesto son integridad, no
firma) y no existen artefactos macOS/Windows (§10.7).

### Condición observable de desbloqueo

Se adopta **un** gestor (el demandado, nunca los cinco en paralelo)
cuando se cumplan las tres, verificables sin interpretar intenciones:

1. **Demanda acreditada de ese gestor concreto**: ≥3 peticiones
   independientes de usuarios (issues/comentarios en el tracker del
   repo) pidiendo instalación o actualización vía ese gestor en una
   release publicada, **o** un empaquetador/mantenedor concreto que
   acepte por escrito mantener la receta y su smoke por release.
2. **Bytes identificables**: existe una release promovida (TASK-525)
   cuyos assets (o su manifiesto TASK-520) un gestor pueda fijar por
   digest; la firma criptográfica, cuando el operador la decida
   (TASK-318), sustituye al digest como ancla, no al revés.
3. **Artefacto de la plataforma destino**: construido y smokeado en
   su baseline/host real (TASK-521 para Linux; TASK-531 cerrado con
   host real para macOS/Windows; baseline equivalente nueva para
   RPM).

Cumplidas, el alcance es el de la AC de TASK-532: PoC de
install/update/uninstall y ownership del gestor sobre los mismos
bytes del candidato, y publicación solo con autorización del
operador. Hasta entonces, el estado correcto es este draft: ni
receta preparada a medias ni paquete publicado «por si acaso».

Lo no verificado: el texto íntegro de `/tmp/r14/propuestas.md#DIST-13`
no era accesible desde el entorno de esta evaluación (el texto
aplicado es el de la descripción de TASK-532, que lo cita); la
demanda fuera de GitHub/el repo (foros, correo, terceros) no se ha
sondeado; los costes por gestor son estimación de orden de magnitud,
no medición (no se ha construido ninguna receta).

## 16. Shell de escritorio: evaluación condicionada a carencia demostrada (TASK-534 / DIST-15, draft)

**Decisión: DEFER — no adoptar ningún shell de escritorio.** Esta
sección responde la pregunta de DIST-15 («si falta acceso
filesystem, asociación de archivos o experiencia multi-ventana
demostrable, pequeño spike Tauri/alternativa con la misma GUI y
contrato de datos; se descarta si no mejora recorrido medido») con
la experiencia actual: PWA instalable (TASK-529) sobre el bundle
autónomo (TASK-522) servido en loopback por la instalación local
(TASK-526, `bevy2d open` + entrada `.desktop`). No se construye
ningún shell ni spike: la condición de DIST-15 es una carencia
*demostrable*, y el inventario de abajo no encuentra ninguna
bloqueante que solo un shell resuelva. No se introduce dependencia
productiva (AC de TASK-534).

### Inventario de carencias (verificado el 2026-12-27)

Método: lectura de `frontend/public/manifest.webmanifest`,
`frontend/src/pwa/registerPwa.ts`, `frontend/src/services/project-backup.ts`
y `frontend/tests/pwa-install-update.spec.ts`; greps literales en
`frontend/src`; `gh issue list --state all` (6 issues:
#132/#130/#92/#15/#14 cerrados, #19 abierto — ninguno de
shell/escritorio/filesystem/rendimiento) y `gh search issues
--repo Rubentxu/bevy-2d-editor` con `tauri`, `electron`,
`escritorio` → sin resultados (ausencia literal). Greps con cero
resultados, literales: `Notification`, `showOpenFilePicker`,
`showSaveFilePicker`, `BroadcastChannel`, `tauri|electron` en
manifiestos del workspace (no hay `src-tauri/`).

| Recorrido / carencia candidata | Estado hoy (evidencia) | ¿Solo lo resuelve un shell? |
| --- | --- | --- |
| Apertura: instalar y abrir el editor | PWA con `display: standalone`, SW y iconos 192/512 (manifiesto); `beforeinstallprompt`/`appinstalled` cableados con banner (`registerPwa.ts`); ruta local equivalente sin instalar nada en el navegador: `bevy2d open` en `127.0.0.1:8000` + `.desktop` en el lanzador de aplicaciones (§13, `scripts/install-user.sh:364`). El test TASK-529 deja `NOT_RUN` literal el disparo de `beforeinstallprompt` en Chrome headless (prerrequisitos verificados; el botón acuerda con ello) | No: ya hay dos aperturas; la PWA instalada y el `.desktop` cubren escritorio sin WebView propio |
| Apertura/edición de ficheros del sistema | El proyecto vive en OPFS del origen (declarado en la `description` del manifiesto: cambiar dominio, puerto o perfil = otro storage). No hay `showOpenFilePicker` (grep vacío): importar es subir/descargar dentro de la app | Parcialmente sí (un shell expondría rutas reales), pero sin recorrido medido que falle: importar/exportar funciona hoy; «imposible» no está demostrado |
| Asociación de extensiones (doble clic abre el editor) | No existe: el manifiesto PWA no declara `file_handlers` y el `.desktop` instalado no declara `MimeType` ni pasa `%f` (`Exec=… bevy2d open`, `install-user.sh:364-376`) | Sí en Linux/Windows vía registro del shell; en la PWA, `file_handlers` es Chromium-only y no declarado. Molestia menor, no bloqueante: nadie lo ha pedido (búsqueda de demanda vacía) y el flujo in-app cubre abrir proyectos |
| Backup / mover el proyecto fuera del navegador | Puente TASK-523: exportar el proyecto OPFS como zip descargable e importar el zip, con guarda de cuota previa (`ensureStorageQuota` en `project-backup.ts`: falla antes de escribir si el origen no cabe, con mensaje accionable). Descargas genéricas vía `a.download` en exportaciones | No: el puente existe y es el contrato vigente (§14: los datos viven en OPFS; el rollback nunca los toca). Un shell daría escritura directa en disco, mejora de comodidad sin demanda acreditada que exija rutas continuas fuera de OPFS (p. ej. mismo proyecto por CLI nativo y por web) |
| Edición | Canvas + WASM en el navegador; sin queja de rendimiento en los 6 issues del repo ni benchmark que atribuya el coste al contenedor web. Un WebView de shell en Linux (WebKitGTK) no es demostrablemente más rápido que Chromium, que es el navegador objetivo de la cartera (§2.1) | No demostrado: ningún recorrido medido empeora por ser PWA; cambiar de motor WebView podría empeorarlo |
| Multi-ventana | Una ventana con paneles desacoplables dentro de la app (Dock/Floating); no hay `window.open` del editor ni `BroadcastChannel` (greps vacíos) ni coordinación entre pestañas más allá del guarda `beforeunload` por pestaña (TASK-151) | Un shell podría abrir ventanas propias, pero DIST-15 exige la experiencia «demostrable»: no hay evidencia de necesidad ni de fallo por compartir OPFS entre pestañas |
| Notificaciones | `Notification` ausente en `frontend/src` (grep vacío). El editor web no tiene trabajos en segundo plano: `ai-proxy`/MCP son binarios nativos aparte (§2.1) | No: no hay evento asíncrono que notificar en la ruta web actual |
| Update | Explícito en ambas rutas por diseño adoptado: SW en espera activado solo con clic del usuario (`applyWaitingUpdate`, sin recarga silenciosa) en la PWA; `bevy2d update <pin local>` / `rollback` sin red ni segundo plano en la instalación propia (§14) | No: la política vigente rechaza el auto-update silencioso (§14); un updater de shell no resuelve una carencia, contradice la decisión |

Separación pedida por la evaluación: carencias reales pero
**molestias menores ya cubiertas** — proyecto confinado a OPFS por
origen con puente zip (TASK-523), sin asociación de extensiones ni
`file_handlers`, sin multi-ventana coordinada, prompt de instalación
`NOT_RUN` en headless — frente a **imposible sin shell**: ninguna
demostrada con recorrido, usuario o medición. Las dos primeras
serían las únicas que un shell haría posibles de raíz (rutas reales
fuera de OPFS y registro de tipos de fichero); ambas carecen hoy de
demanda acreditada y de fallo medido.

### Coste de seguridad y mantenimiento si se adoptara

Un shell (Tauri/WebView nativo/equivalente) añadiría, por release y
por plataforma: cadena de empaquetado y firma/notarización propia,
superficie de puente JS↔nativo con capacidades de filesystem que
la PWA no tiene (cada permiso es superficie de ataque nueva sobre
el mismo contrato de datos), varianza de motor WebView entre
sistemas (WebKitGTK/WebView2) frente al único motor objetivo
actual, y un segundo canal de update que debe reconciliarse con
§14. Hoy además macOS/Windows son `NOT_RUN` (TASK-531): el shell
no arregla esa ausencia, la multiplica por plataforma.

### Condición observable de reapertura

Se abre un spike acotado (misma GUI y contrato de datos, sin
recrear el frontend) cuando se cumpla al menos una, verificable
sin interpretar intenciones:

1. **Demanda de ruta real**: ≥3 peticiones independientes de
   usuarios en el tracker pidiendo abrir/guardar proyectos en
   rutas del sistema fuera de OPFS (o trabajar el mismo proyecto
   desde la web y desde los binarios nativos) en una release
   publicada, o un fallo medido del puente zip (cuota OPFS
   insuficiente repetida con proyectos reales, con cifras).
2. **Asociación/multi-ventana**: petición acreditada de doble-clic
   sobre ficheros del editor o de colaboración multi-ventana con
   un recorrido concreto que la PWA no pueda servir.
3. **Rendimiento**: benchmark reproducible del canvas en Chromium
   por debajo de un umbral declarado, con evidencia de que un
   WebView de shell lo supera en la misma máquina.

Hasta entonces el estado correcto es este draft: ni spike «por si
acaso» ni dependencia productiva.

Lo no verificado: no se ha construido ni medido ningún shell (es
la conclusión, no una omisión: DIST-15 manda descartar sin mejora
de recorrido medido y tampoco hay recorrido medido que falle); el
prompt de instalación PWA en navegador gráfico real queda `NOT_RUN`
heredado del test TASK-529 en headless, y el ejercicio GUI del
bundle es el de TASK-522 (§13); la demanda fuera de GitHub/el repo
(foros, correo, terceros prácticos) no se ha sondeado; el texto
íntegro de `/tmp/r14/propuestas.md#DIST-15` no era accesible
(las citas son de la descripción de TASK-534, que lo reproduce).

## 17. Distribución OCI headless y flotas/airgap: evaluación condicionada a demanda (TASK-533 / DIST-14, draft)

**Decisión: no adoptar todavía ninguna imagen OCI de producto.**
Esta sección es la evaluación del draft DIST-14 («si hay
CI/equipos administrados, evaluar imagen OCI versionada/digest para
CLI/MCP y bundle estático; instalación por usuario o gestor
corporativo, mirror de assets firmados y manifest offline; no añadir
Kubernetes ni SaaS por defecto»), no un compromiso de mantener
imágenes. No se construye ninguna imagen de producto —el entregable
de TASK-533 es esta evaluación encajada— y no se toca la
instalación de usuarios existente (§13/§14). El encaje técnico es
alto (casi todo el producto ya es headless); lo que no existe es el
caso que DIST-14 pone como premisa, y sin ese caso una imagen sería
un canal sin consumidor.

### Evidencia de demanda: ausencia literal en el repo

Búsqueda ejecutada el 2026-12-27 sobre el repo y sobre GitHub
(solo lectura), con el mismo método que §15:

- **GitHub Issues**: `gh issue list --state all` devuelve 6 issues
  en total (cerrados #132, #130, #92, #15, #14; abierto #19, un
  panic de `SystemTime::now()` en wasm32). Ninguno trata de OCI,
  contenedores, CI/empresa, flotas ni airgap.
- **Repo**: grep de `\bOCI\b` solo alcanza a las notas-propuesta de
  TASK-532/533/534/535/536 en `backlog/`, a este plan (§5: «Imagen
  OCI | — | No existe contenedor del producto; sin canal») y a §15.
  `airgap` aparece únicamente en el título/descripción/nota de la
  propia TASK-533; los únicos `flota` fuera de ella son la forma
  verbal en TASK-134/TASK-355 (falsos positivos). `mirror` solo
  aparece en el propio texto de DIST-14 aplicado en TASK-533. No
  hay ningún issue, doc o tarea que pida desplegar en contenedor,
  pinear sin red o administrar una flota.
- **Este plan**: ningún canal OCI está declarado (§5), ni registro,
  ni mirror, ni manifest offline de despliegue; el único manifest
  offline existente es el del candidato TASK-520/§12, que sirve
  también de ancla si el desbloqueo llegara.

Es decir: la condición que DIST-14 pone primero («si hay
CI/equipos administrados») no está acreditada por ninguna evidencia
en el repo, igual que en §15 y §16. La AC#1 de TASK-533 exige
precisamente «un caso real CI/empresa»: sin ese caso nombrado, la
AC no es ejecutable, no incumplida en falso.

### Infraestructura OCI existente (build, no producto)

| Pieza | Estado evidenciado | Qué prueba / qué no |
| --- | --- | --- |
| `docker/baseline-build/Dockerfile` (TASK-521) | Único `Dockerfile` del repo: `FROM ubuntu:24.04@sha256:2cdbdced…` (build-essential + libs de Bevy), sin toolchain Rust dentro (se monta la fijada del host) | Es el entorno de **build** de la baseline glibc 2.39 (§2.4), no una imagen del producto: no copia binarios, bundle ni runtime de servicio, y no define `USER`, `ENTRYPOINT` ni puerto |
| `scripts/build-baseline.sh` + `scripts/check-abi.sh` | Podman preferido (rootless `--userns=keep-id`), docker de reserva (`--user uid:gid`); build `--locked --offline` con cache cebada | El repo ya opera un motor OCI con digest fijado y sin root en la práctica — patrón reutilizable para un smoke de producto, no el producto |
| `scripts/smoke-baseline.sh` | Ejecuta los 8 binarios del candidato extraído en Ubuntu 24.04 pelado con `--network none`, sin compilador ni checkout, montado read-only; resultado §2.4: `PASS=8 FAIL=0` (solo arranque `--help`/`--version`) | Prueba que los bytes arrancan sin red ni pantalla; **no** prueba ningún recorrido semántico dentro del contenedor (`NOT_RUN` hasta el desbloqueo) |
| Imagen local presente | `podman images` (sondeo 2026-12-27): `bevy2d-baseline-build:24.04` ≈ 802–891 MB | Confirma el motor disponible; ninguna imagen de producto existe en local ni en registro alguno |
| Pipeline de release | `pipelines/release/release.pipeline.kts` menciona contenedor solo para la baseline (§2.4) | Sin etapa OCI, sin registro, sin compose/Kubernetes (DIST-14 los prohíbe por defecto) |
| OpenSandbox de Code Mode | Imágenes **de terceros** ya presentes en despliegues locales (`opensandbox/execd:release-1.3.0`, `opensandbox/egress`, `node:latest`; `docs/code-mode-opensandbox.md`) | Son el proveedor de sandbox, no distribución nuestra: no se redistribuyen ni se versionan desde este repo |

### Encaje headless por superficie

Criterio: ¿tiene sentido hoy dentro de un contenedor sin pantalla,
con volumen explícito, sin root y sin secretos embebidos? Las ocho
herramientas ya nacieron headless (stdio/JSON o HTTP loopback, §2.1)
y el smoke §2.4 las arrancó en un contenedor pelado; el contrato de
hermanos (§2.1: el SDK spawnea `editor-scene-cli`/`editor-sdk-server`/
`editor-mcp-server` desde PATH y `editor-code-mode` localiza a
`editor-mcp-server` como hermano) implica **una** imagen multi-tool
con los 8 binarios + bundle, no una imagen por herramienta.

| Superficie | Transporte / estado | Encaje OCI |
| --- | --- | --- |
| `editor-scene-cli` | stdio→JSON, `--project-dir` en filesystem; exit codes tipados | **Pleno**: corrida one-shot con el proyecto en un volumen montado; es el caso CI natural de DIST-14 |
| `editor-mcp-server` | MCP por stdio (rmcp, sin HTTP) contra `--project-dir` | **Pleno con matiz**: el host MCP habla por stdio, así que en flota el host debe ejecutar el contenedor (o exec dentro de él) por sesión; no es un servicio HTTP que se exponga tal cual |
| `editor-sdk-server` + SDK TS (TASK-527) | NDJSON por stdio, proceso persistente que spawnea hermanos; el `.tgz` ya se consume fuera del checkout contra binarios baseline con compatibilidad comprobada | **Pleno con el mismo matiz**: imagen con runtime Node + los 8 binarios; el consumidor Node corre dentro o el host lanza el contenedor |
| `editor-doctor-cli` / `editor-playtest-cli` | Batch por CLI (`check`/`verify`…), JSON `ok:false` en error de uso | **Pleno**: el caso flota/CI más claro — verificación por lotes sin red ni secretos |
| `play-scene` | Runner scriptado (`HeadlessRunner`), línea `RESULT`, exit 0–3 | **Encaja** para replays CI; el arranque en contenedor está probado (§2.4), el recorrido semántico completo dentro, no (`NOT_RUN`) |
| Bundle web + `serve-bundle.mjs` (TASK-522) | Estático servido por `node:http` sin dependencias (defecto loopback `127.0.0.1:8000`, `PORT`/`HOST` por env), 404 sin fallback SPA para ficheros | **Encaja como estático** en cualquier servidor; el navegador y su OPFS quedan fuera del contenedor (los datos web no son un volumen), y servir a una flota exige decidir binding/TLS fuera de la imagen |
| `ai-proxy` | HTTP loopback (axum), exige `OPENAI_API_KEY` no vacía por entorno (nunca registrada) | **No encaja en airgap puro**: sin secretos embebidos la clave debe inyectarse por env/secret del gestor, y aun así necesita egreso a la API de OpenAI; en una imagen offline debe excluirse o declararse la excepción de egreso |
| `editor-code-mode` | Cliente fail-closed: sin proveedor OpenSandbox alcanzable rechaza todo (`provider_unavailable`, exit 9); clave solo por `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`, `http` solo en loopback | **No aporta por sí solo**: contenedorizar el cliente no crea el sandbox — el proveedor necesita su propio runtime Docker anidado/rootless (§ de Code Mode); su sitio es junto al proveedor, no una imagen nuestra aislada |

Frente a la AC#1, el estado honesto es: sin red externa (probado
para arranque, §2.4; falta el recorrido semántico y el mirror),
volumen explícito (`--project-dir`; el bundle web no lo usa),
no root (patrón rootless ya usado en build/smoke; falta el `USER`
de una imagen de producto, que no existe), sin secretos embebidos
(ya garantizado por diseño en `ai-proxy`/`editor-code-mode`: clave
solo por entorno; la imagen no debe hornear ninguna) y versiones
reproducibles (manifest TASK-520 + promoción §12 dan digest por
artefacto/binario; falta el registro/mirror donde pinear).

### Condición observable de desbloqueo

Se construye **una** imagen (multi-tool + bundle, Linux x86_64 de la
baseline TASK-521) cuando se cumplan las tres, verificables sin
interpretar intenciones:

1. **Caso real nombrado**: una organización/equipo CI concreto pide
   instalar y pinear esta release sin red externa (issue en el
   tracker o acuerdo escrito con el responsable), declarando qué
   superficies necesita. Es la premisa literal de DIST-14 y de la
   AC#1; sin ella no hay consumidor que justifique mantener capas
   por release.
2. **Bytes identificables**: existe una release promovida (TASK-525)
   con su manifest TASK-520 fijable por digest; la firma pendiente
   (TASK-318, decisión OIDC del operador) sustituirá al digest como
   ancla cuando exista, junto al mirror de assets firmados y el
   manifest offline que DIST-14 presupone.
3. **Contrato de despliegue declarado**: volumen del proyecto,
   usuario no-root, variables/secretos por entorno y política de
   egreso explícitos — en particular, si `ai-proxy` entra (egreso a
   OpenAI declarado, no airgap puro) o queda fuera, y dónde vive el
   proveedor OpenSandbox si entra `editor-code-mode`.

Cumplidas, el alcance es el de la AC de TASK-533: la imagen se
construye **desde los bytes del candidato** (nunca recompilando en
la imagen), se verifica sin red, read-only y sin root con un
recorrido semántico real por superficie (más allá del `--help` de
§2.4), y se publica solo con autorización del operador y un
registro/mirror decidido por él. Estimación de orden de magnitud
(no medida: no se ha construido ninguna imagen): PoC de
build+smoke semántico+docs ≈ 2–4 días tras el desbloqueo;
recurrente por release ≈ minutos si entra como etapa del pipeline
de release, más la operación del registro/mirror, que es
infraestructura del operador y no de este repo. Hasta entonces, el
estado correcto es este draft: ni imagen preparada a medias ni
canal OCI «por si acaso».

Lo no verificado: el texto íntegro de `/tmp/r14/propuestas.md#DIST-14`
no era accesible desde el entorno de esta evaluación (el texto
aplicado es el de la descripción de TASK-533, que lo cita); la
demanda fuera de GitHub/el repo (foros, correo, terceros) no se ha
sondeado; ningún recorrido semántico se ha ejecutado dentro de un
contenedor de producto (solo el arranque `--help` de §2.4 sobre
bytes montados); no existen artefactos macOS/Windows (§10.7), así
que una imagen solo podría ser Linux x86_64; el coste es estimación,
no medición (no se ha construido ninguna imagen, por diseño del
draft).

## 18. Canal nightly: evaluación condicionada a cohorte de validadores (TASK-536 / DIST-17, draft)

**Decisión: no abrir todavía ningún canal nightly.** Esta sección
es la evaluación del draft DIST-17 («Stable y beta/RC cubren primera
entrega; nightly solo si hay usuarios que necesitan commits
frecuentes y evidencias automáticas identificadas»), no un
compromiso de mantener builds intermedios. No se crea canal, rama
ni schedule alguno, y no se toca la instalación de usuarios
existente (§13/§14). El encaje técnico es reutilizable en gran
parte (520/521/524/525 ya producen candidatos identificados,
certificados y promocionables en beta); lo que no existe es la
cohorte que DIST-17 pone como premisa, y sin cohorte un nightly
sería un segundo canal estable sin consumidores que lo validen.

### Evidencia de cohorte: ausencia literal (0 validadores)

Búsqueda ejecutada el 2026-12-27 sobre el repo y sobre GitHub
(solo lectura), con el mismo método que §15/§17:

- **GitHub Issues**: `gh issue list --state all` devuelve 6 issues
  en total (cerrados #132, #130, #92, #15, #14; abierto #19, un
  panic de `SystemTime::now()` en wasm32). `gh search issues
  --repo Rubentxu/bevy-2d-editor` por término, conteo literal:
  `nightly` 0, `beta` 0, `prerelease` 0, `pre-release` 0,
  `validator` 0, `validador` 0, `cohorte` 0, `cohort` 0,
  `preview` 0. El único término con resultado es `snapshot` (1):
  #132 cerrado, cuyo título («Integrate v0.86.1 stabilization
  wave…») no pide builds no estables.
- **Releases publicados**: `gh release list --json
  tagName,isPrerelease,isDraft` devuelve 7 releases
  (v0.110.13, v0.110.12, v0.91.0, v0.90.0, v0.89.0, v0.88.0,
  v0.87.0), **0 prerelease y 0 draft**; v0.110.13 y v0.110.12
  confirman `isPrerelease=false, isDraft=false`. No ha existido
  nunca un artefacto no estable que consumir.
- **Consumo estable acreditado (único público)**: la release
  v0.110.13 registra descargas por asset de 2 (nativo), 2 (web),
  1 (SBOM) y 3 (`SHA256SUMS`) — una audiencia estable de orden
  unitario, y ninguna evidencia de que esa audiencia quiera
  commits intermedios.
- **Repo**: grep de `nightly` fuera de `backlog/` y archivos de
  sesión solo alcanza a la «nightly» de CI — suites pesadas
  nocturnas de ADR-0044/`docs/specs/ci-quality-gates.md`
  (`nightly-full.yml` como spec, sin workflow real: no existe
  `.github/workflows/`) y al corpus de rendimiento G6 —, nunca a
  un canal de distribución, un usuario que consuma builds
  inestables o un validador nombrado. En `scripts/` y
  `pipelines/` hay 0 hits de `nightly`; los únicos no-estables
  son el canal `beta` de TASK-525 (abajo), consumido hoy solo
  por fixtures locales (`scripts/test-promote-release.sh`,
  `scripts/test-update-rollback.sh`), sin ningún usuario externo
  nombrado.

Es decir: la cohorte acreditable hoy es **0**, igual que la
demanda en §15/§16/§17. La premisa literal de DIST-17 («solo si
hay usuarios que necesitan commits frecuentes») no está
acreditada por ninguna evidencia en el repo.

### Qué costaría sobre lo ya entregado (TASK-520 / 521 / 524 / 525 / 526)

| Pieza | Estado evidenciado | Trabajo nightly si se adoptara |
| --- | --- | --- |
| PipelineK de release (§6) | `pipelines/release/release.pipeline.kts`: `build-baseline` (TASK-521, gate ABI glibc 2.39) → WASM release + vite → `package-release.sh` (TASK-520) → smoke → certificación (TASK-524) → promoción beta (TASK-525). Sin etapa de publicación y **sin schedule**: grep de `cron\|schedule\|nightly` en `pipelines/` y `justfile` = 0; no hay CI remota (`.github/workflows/` no existe) | El pipeline es reutilizable por corrida tal cual. Lo que no existe es quién lo dispara a diario: scheduler + runner dedicado con toolchain fijada y cache cebada (infraestructura del operador, no de este repo, igual que en §17) |
| Identidad del candidato (TASK-520, §3/§4) | `CANDIDATE_ID="$VERSION-$COMMIT_SHORT-$TRIPLE"` (`scripts/package-release.sh:124`); `VERSION` es la SemVer única del workspace contrastada contra frontend/SDK/`RELEASE_VERSION`, y el tag previsto es `v<VERSION>` | **Deriva estructural**: entre bumps de versión, nightlies sucesivas compartirían `VERSION` y nombre de tarball (`bevy2d-editor-<ver>-native-<triple>`) con bytes y commit distintos, y el `planned_tag` ya existiría (bloqueo stable correcto, §12, pero identidad visible `--version` idéntica para bytes distintos). Un nightly honesto necesita un esquema prerelease propio (p. ej. `<ver>-nightly.<fecha>.<commit7>`) en la derivación de versión, los contrastes de coincidencia, `BUILD-INFO`, el manifiesto y `scripts/test-release-candidate-identity.sh`; atajarlo reintroduce exactamente la ambigüedad que TASK-520 eliminó |
| Promoción (TASK-525, §12) | `scripts/promote-release.sh` acepta solo `--channel stable\|beta`, obligatorio y **sin default**; beta exige recomputo de identidad y certificación sin FAIL, y registra dirty/`tag`/NOT_RUN/SBOM como `stable_blockers` sin renombrar bytes | Un tercer canal `nightly` con garantías más débiles que beta (¿admite FAIL? ¿admite dirty?) es una decisión de política nueva, no un flag: toca `promote-release.sh`, el `RELEASE-MANIFEST.json` y la suite de 41 asserts de `test-promote-release.sh`. Si admitiera FAIL, dejaría de cumplir la premisa de DIST-17 («evidencias automáticas identificadas») |
| Instalación y update (TASK-526/530, §13/§14) | `scripts/install-user.sh` valida en dirs promovidos `channel ∈ {stable, beta}` (l.173-175) y guarda el canal en el receipt; `bevy2d update` es un pin local explícito, sin red, sin segundo plano y sin auto-update; el rollback conserva la generación anterior y nunca toca los datos OPFS | El opt-in viable es extender ese mismo flujo (`channel=nightly` validado aparte en instalador y en el binding de update, con sus tests), **nunca** un repositorio rolling que `update` siga solo ni un default de `install-user.sh`: contradiría la política adoptada en §14 y en el AC#2 de TASK-525 (beta «explícito y opt-in») |
| Certificación por corrida (TASK-524, §11) | Coste medido sobre el candidato real certificado: las superficies suman ~40 s (verify-520 5 s, baseline-startup 3 s, web-bundle-journey 25 s, webmcp-real 6 s, resto ~1 s; build pesado aparte, no medido aquí). Resultado global permanente: `NOT_RUN` por `code-mode-functional` y `webmcp-real` | Cada nightly nacería `NOT_RUN` global mientras esas dos superficies sigan sin proveedor/navegador real; sin cohorte que sepa distinguirlo, la «evidencia automática» no discrimina regresiones nuevas de NOT_RUN heredados |
| Tamaño y retención | Candidato §11: nativo 110165191 B + web 13522073 B ≈ 124 MB por candidato (más SBOM y la copia promovida si se conserva) | Política mínima si se abriera: conservar solo los últimos 7–14 días (y el último verde), borrar el resto. Sin poda, un candidato diario acumula ≈3,7 GB/mes solo en candidatos (≈7,4 GB/mes contando la copia promovida); publicar cada nightly como release de GitHub multiplicaría además el ruido de releases (hoy 7 en total, 0 prerelease) |

Estimación de orden de magnitud (no medida: no se ha construido
ningún nightly): identidad prerelease + tercer canal
promoción/instalación + tests ≈ varios días de trabajo tras el
desbloqueo; recurrente por corrida, el build completo de la
baseline + WASM release + vite domina (no cronometrado en esta
evaluación) más ~40 s de certificación y ~124 MB de retención
temporal. El scheduler/runner y su almacenamiento son coste de
infraestructura del operador.

### Riesgos que introduce

1. **Rotura silenciosa adoptada como default.** Todo el sistema
   vigente es anti-silencioso por diseño: canal obligatorio sin
   default (§12), update solo por pin local (§14), SW de la PWA
   activado solo con clic (§16). Un nightly «cómodo» (latest,
   descarga automática, seguir el canal) invertiría esa política
   y pondría bytes con FAIL o NOT_RUN como consumo por defecto.
2. **Deriva de identidad entre nightly y estable.** Compartir
   `VERSION`, nombres de tarball y tag previsto con commits
   distintos (arriba) hace indistinguibles dos productos con
   distinta identidad real; el precedente correcto es beta (§12):
   mismos bytes, solo cambia el canal — imposible a diario, porque
   el commit cambia a diario.
3. **OPFS incompatible (AC#1).** Instalación propia y nightly
   servirían el bundle en el mismo origen loopback
   (`127.0.0.1:8000`, §13), es decir el **mismo OPFS**. El marco
   de migración SEM-5 (`crates/editor-model/src/migration.rs`)
   falla ruidosamente con `UnsupportedVersion` ante documentos
   más nuevos que el editor — no hay corrupción silenciosa —,
   pero el rollback de §14 solo revierte binarios/payload, nunca
   los datos OPFS: quien abra un proyecto real creado por un
   nightly quedaría atrapado en ese canal hasta que el estable
   alcanzara su versión de formato. La AC exige no mezclar
   nightlies con OPFS incompatible: o la cohorte usa un
   perfil/origen desechable declarado, o se le prohíbe abrir
   proyectos reales que no pueda perder.
4. **Soporte multiplicado sin consumidor.** Es la premisa de la
   oleada 4 de DIST-17 («no multiplicar ramas, builds o soporte
   por defecto»): cada nightly convierte commits intermedios en
   soporte potencial, y diluye el invariante vigente de que una
   release exige todas las cohortes obligatorias sobre el mismo
   candidato (`docs/specs/quality-fitness-gates.md`).

### Recomendación y condición observable de desbloqueo

**Recomendación: no abrir todavía; tampoco preparar el canal a
medias** (mismo criterio que §15–§17: ni identidad prerelease ni
tercer canal «por si acaso»). Se abre el canal únicamente cuando
concurran las tres, verificables sin interpretar intenciones:

1. **Cohorte mínima acreditable**: ≥3 validadores independientes
   nombrados (usuarios reales, no fixtures de test) que pidan
   commits frecuentes en una release publicada (issues o
   comentarios en el tracker) y acepten por escrito la identidad
   nightly distinta, la ausencia de garantía de compatibilidad
   de datos/OPFS y reportar fallos con `candidate_id` + commit.
   Es el mismo umbral ≥3 ya adoptado en §15/§17 y la premisa
   literal de DIST-17.
2. **Opt-in que nunca sea el default**: `channel=nightly`
   validado como canal separado en promoción e instalación
   (§12/§13), con instalación y update solo por pin explícito de
   directorio (flujo §14 intacto: sin red, sin seguimiento
   rolling, sin default en `install-user.sh`), marca prerelease
   si se publicara en GitHub, y origen/perfil OPFS desechable o
   consentimiento explícito de incompatibilidad para la cohorte.
3. **Evidencia automática identificada por corrida**: runner del
   operador que ejecute el pipeline de release completo (§6) con
   schedule declarado, publique solo certificaciones sin FAIL
   (los NOT_RUN heredados nombrados por superficie, §11) y
   aplique la retención corta de arriba (últimos 7–14 días + último
   verde), con el coste de build/almacenamiento aceptado por el
   operador.

Cumplidas, el alcance sigue siendo el de la AC#1 de TASK-536:
decisión con coste medido (esta sección aporta las cifras de
certificación, tamaño y descargas) y política de
retención/compatibilidad declaradas antes de construir el primer
nightly, sin mezclarlo con el canal estable ni con el OPFS de
proyectos reales.

Lo no verificado: el texto íntegro de `/tmp/r14/propuestas.md#DIST-17`
no era accesible desde el entorno de esta evaluación (el texto
aplicado es el de la descripción de TASK-536, que lo cita); la
demanda fuera de GitHub/el repo (foros, correo, terceros) no se
ha sondeado; no se ha ejecutado ninguna corrida nightly ni
cronometrado el build completo de la baseline en modo
programado (los ~40 s y ~124 MB son de la certificación y el
candidato de §11, no de un nightly); las descargas por asset son
las registradas por GitHub para v0.110.13 en la fecha de la
evaluación y no prueban identidad de los descargantes; la firma
sigue `NOT_RUN` (TASK-318), también para un hipotético nightly.

## 19. Publicación en crates.io: evaluación condicionada a consumidores Rust (TASK-535 / DIST-16, draft)

**Decisión: no publicar todavía en crates.io.** Esta sección es la
evaluación del draft DIST-16 («no bloquear el binario ni web por
publicación de librerías; refinarse/reabrirse si aparece demanda y
cuenta autorizada»), no un compromiso de publicar: no se renombra
ningún manifiesto, no se ejecuta ningún `cargo publish` real y no se
tocan §5/§5.1, que siguen vigentes (nombres decididos en TASK-348,
correcciones de manifiesto exigidas y estado *Blocked*). El veredicto
no es técnico («imposible»): tres crates ya empaquetan en dry-run y
los nombres `bevy2d-*` están libres hoy. Lo que no existe es el
consumidor Rust externo que el propio DIST-16 pone como premisa, y
sin él publicar sería asumir el mantenimiento de nueve paquetes —
renombrado, bumps coordinados, compatibilidad semver pública —
«por si acaso».

### Evidencia de demanda: ausencia literal en el repo y en el tracker

Búsqueda ejecutada el 2026-12-27 sobre el repo (ficheros versionados)
y sobre GitHub (solo lectura), con el mismo método que §15–§17:

- **GitHub Issues**: `gh issue list --state all` devuelve 6 issues
  en total (cerrados #132, #130, #92, #15, #14; abierto #19, un
  panic de `SystemTime::now()` en wasm32). Ninguno trata de crates,
  librerías Rust ni consumo embebido. `gh search issues
  --repo Rubentxu/bevy-2d-editor` con `crates.io OR "cargo add" OR
  crate OR libreria OR library` → `[]` (sin resultados).
- **Repo**: `crates.io` fuera de `Cargo.lock` (cuyas URLs son
  *nuestras* dependencias aguas arriba, no demanda de las nuestras)
  aparece en 26 líneas de 7 ficheros, todos internos: este plan
  (16, §1/§5/§5.1/§6/§10), TASK-315 (3), TASK-348 (2), el comentario
  del SBOM en `scripts/generate-sbom.mjs` (2) y 3 comentarios
  incidentales ajenos (metadatos de Bevy en `editor-model`,
  ruta del registro en un hook TS). `cargo add` → 0 líneas;
  dependencia git propia (`git = "https://github.com/Rubentxu/…"`)
  → 0 líneas. No hay ningún `Cargo.toml` en `examples/`, `kits/` ni
  `gallery/` (son assets de escena/datos, no crates consumidores
  externos), y el README no contiene instrucciones de consumo como
  librería Rust (su única línea `cargo` es `just setup` instalando
  herramientas de desarrollo).
- **Registro (sondeo de solo lectura, API pública de crates.io,
  2026-12-27)**: los diez nombres actuales del workspace devuelven
  HTTP 404 salvo `ai-proxy` → HTTP 200 (crate de un tercero,
  `max_version 0.0.2-rc.17`, «The runtime firewall for AI…»); los
  nueve nombres decididos `bevy2d-*` de §5.1 devuelven también 404.
  Es decir: ningún crate nuestro está publicado (cero *reverse
  dependencies* posibles) y ningún nombre `bevy2d-*` está ocupado
  hoy — un 404 no reserva el nombre (sin cambios respecto al
  sondeo de TASK-348 del 2026-12-25).
- **Consumo existente = solo interno**: en el grafo del workspace,
  `editor-model` tiene 7 consumidores internos, `gameplay-runtime`
  5, `editor-protocol` y `editor-application` 3 cada uno,
  `examples-bevy-harness` y `editor-storage-web` 1 (vía target),
  y `editor-bevy` 1; `ai-proxy`, `editor-wasm` y
  `editor-semantic-cohort` tienen 0. Es *dogfooding* del propio
  repo, no demanda externa: TASK-520/521/526/530 y el bundle de
  TASK-522 sirven hoy a los consumidores reales (navegador,
  agentes e instaladores) sin pasar por crates.io, y un consumidor
  Rust podría ya fijar dependencia git por tag desde el repo
  público sin coste de registro alguno. crates.io añadiría
  índice, versionado descubrible y docs.rs — no capacidad nueva
  de consumo.

### Inventario por crate y bloqueos si se preparara (auditoría 2026-12-27)

Los 10 manifiestos `crates/*/Cargo.toml` declaran ya `license =
"MIT OR Apache-2.0"` (SPDX corregido desde el `Apache-2.2` inválido
de §5), `description` y `repository` (TASK-315, commit `f66dab8`):
las correcciones 1–2 de §5 están aplicadas, y la 3 está aplicada
mecánicamente (`version.workspace = true` → 0.110.13, y toda
dependencia interna normal/target declara `version = "0.110.13"`
junto a su `path`), aunque la decisión de publicar en 0.110.13
frente a reiniciar en 0.1.0 sigue sin registrarse. Los textos
`LICENSE-MIT`/`LICENSE-APACHE` raíz (los que viajan en el bundle de
TASK-522) existen, pero **no viajan en el paquete cargo**: ningún
directorio de crate contiene `LICENSE*` ni `README.md`, y
`cargo package --list -p editor-model` (árbol limpio de HEAD)
enumera 119 ficheros sin una sola licencia ni readme. Pruebas de
empaquetado ejecutadas en ese mismo árbol limpio con
`cargo publish --dry-run --no-verify` (sin subir nada):

| Crate actual → nombre decidido (§5.1) | Dry-run `--no-verify` | Bloqueos específicos |
| --- | --- | --- |
| `editor-model` → `bevy2d-editor-model` | **Empaqueta** (119 ficheros) | Comunes. Sin dependencias internas; único crate con *metadata* docs.rs. El más listo |
| `gameplay-runtime` → `bevy2d-gameplay-runtime` | **Empaqueta** (16 ficheros) | Comunes. La *feature* `bevy2d` (defecto) arrastra Bevy opcional; sin ella es superficie pura |
| `ai-proxy` → `bevy2d-ai-proxy` | **Empaqueta** (25 ficheros), pero el nombre actual está ocupado (HTTP 200, tercero) | Comunes + renombrado obligatorio. Lib + bin (`main.rs`): su canal natural es el tarball (§2.1), no el registro |
| `editor-protocol` → `bevy2d-editor-protocol` | Falla: «no matching package named `editor-model` found» en el índice | Comunes + orden de grafo (ver abajo) |
| `editor-storage-web` → `bevy2d-editor-storage-web` | Falla: ídem (`editor-model`) | Comunes + orden. Deps wasm32 correctamente gateadas; valor externo solo en navegador (OPFS) |
| `examples-bevy-harness` → `bevy2d-examples-harness` | Falla: ídem (`editor-model`) | Comunes + orden. Candidato plausible (ejecutar escenas sin editor), pero consume `editor-model` + `gameplay-runtime` + Bevy |
| `editor-application` → `bevy2d-editor-application` | Falla: ídem (`editor-model`) | Comunes + orden. Empaqueta 2 binarios; su defecto arrastra Bevy vía `playtest-execution`; 5 *dev-deps* por `path` sin `version` |
| `editor-bevy` → `bevy2d-editor-bevy` | Falla: «no matching package named `editor-application`» | Comunes + orden. Empaqueta 5 binarios; deps `wasm-bindgen` incondicionales (compilan en nativo — `js-sys` verificado suelto —, pero su superficie útil es wasm32); 1 *dev-dep* por `path` sin `version` |
| `editor-wasm` → `bevy2d-editor-wasm` | Falla: ídem (`editor-application`) | Comunes + orden + decisión de producto: `crate-type = [cdylib, rlib]` con `[lib] name = "editor_application"` (el mismo nombre de lib que `editor-application`); el `cdylib` alimenta el bundle y el `rlib` es *glue* wasm-bindgen para el navegador — publicarlo exige decidir si es un crate wasm32 publicable o excluirse como la cohorte |
| `editor-semantic-cohort` (sin nombre decidido) | Error explícito: «cannot be published» (`publish = false`) | Excluido por diseño (cohorte de tests TASK-392, posterior a la tabla de §5.1: el workspace pasó de 9 a 10 miembros). Mantener `publish = false` |

Bloqueos comunes a los nueve candidatos (la preparación, no la
publicación, en una tarea dedicada si se desbloquea):

1. **Renombrado `bevy2d-*` decidido y no aplicado** (§5.1): los
   manifiestos conservan los nombres actuales; para `ai-proxy`
   publicar con el nombre actual es imposible (ocupado). Implica
   renombrar `package.name` y las claves de dependencia interna en
   todo el workspace, re-sondeando cada nombre el mismo día (el
   404 de hoy no reserva).
2. **Fijar `[lib] name` antes de renombrar**: salvo `editor-wasm`,
   ningún crate fija el nombre de su librería; renombrar el paquete
   cambiaría el nombre de crate por defecto
   (`editor_model` → `bevy2d_editor_model`) y rompería las rutas
   `use` de los siete consumidores internos. La preparación debe
   fijar primero `[lib] name = "<actual>"` en cada crate y probar
   que el workspace compila sin tocar una sola ruta `use`.
3. **Licencias y README dentro del paquete**: incluir los textos
   MIT/Apache en cada crate (hoy no viajan, ver arriba) y un
   `README.md` mínimo por crate con el ejemplo de consumo; sin
   `homepage`/`documentation`/`keywords`/`categories` (ausentes en
   los 10) el registro funciona, pero la página del crate queda
   sin superficie de descubrimiento.
4. **MSRV declarada**: ningún crate declara `rust-version`;
   9 usan `edition = "2024"` (Rust ≥ 1.85 implícito) y `ai-proxy`
   `edition = "2021"`. Declarar `rust-version` por crate tras
   probarla, no por inferencia de la edition.
5. **Decisión de versión registrada** (§5 punto 3): publicar en el
   tren 0.110.13 o reiniciar en 0.1.0 como conjunto, consciente de
   que la primera publicación fija compatibilidad semver pública
   desde ese número.
6. **Orden de grafo en la verificación**: seis de nueve dry-runs
   ya fallan *antes* de empaquetar porque sus dependencias internas
   aún no existen en el índice — por construcción, el dry-run
   completo de un dependiente solo puede pasar tras subir sus
   hojas. Es la causa literal de que la AC#1 de TASK-315 siga sin
   marcar pese a estar Done como bloqueada: la preparación debe
   verificar dependientes desde el paquete extraído (reescribiendo
   `path`→versión) y reservar el dry-run contra el índice para
   después de la primera subida autorizada, crate a crate en
   orden (`editor-model`/`gameplay-runtime`/`ai-proxy` primero).

### Condición observable de desbloqueo

Se prepara (y solo entonces se publica) cuando se cumplan las tres,
verificables sin interpretar intenciones:

1. **Consumidor Rust concreto nombrado**: un proyecto u organización
   externa identificable (repositorio, issue enlazado o acuerdo
   escrito con su responsable) que se comprometa a depender de al
   menos un crate `bevy2d-*` concreto fijando versión en una release
   publicada de este repo, **o** ≥3 peticiones independientes de
   usuarios en el tracker pidiendo consumo vía crates.io. El
   consumo interno del workspace (§2.3) y las menciones de este
   plan no cuentan como demanda: es la premisa literal de DIST-16
   («solo si hay consumidores Rust») y de la AC de TASK-535.
2. **Cuenta y autorización del operador**: cuenta de crates.io del
   operador (con token acotado a la familia `bevy2d-*`) y
   autorización explícita de publicación — la que DIST-16 llama
   «cuenta autorizada» y TASK-315 dejó registrada como bloqueada
   en su AC#2. Ninguna evidencia en el repo acredita hoy ninguna
   de las dos; no se simulan.
3. **Preparación mecánica verificable** (tarea dedicada posterior a
   esta evaluación): re-sondeo de nombres el día del renombrado
   (404 en la API ese mismo día), `[lib] name` fijados con el
   workspace verde sin tocar rutas `use`, textos de licencia y
   README mínimo dentro de cada paquete, `rust-version` probada
   por crate, decisión de versión registrada (punto 5) y dry-run
   de las hojas en verde con la verificación de dependientes
   hecha desde el paquete extraído (punto 6).

Cumplidas, el alcance es el mínimo que el consumidor nombre —
empezando por las hojas (`bevy2d-editor-model`,
`bevy2d-gameplay-runtime` y, si el grafo lo exige,
`bevy2d-editor-protocol`), nunca los nueve por defecto— y
`editor-semantic-cohort`/`editor-wasm` quedan fuera salvo petición
wasm32 explícita separada. Estimación de orden de magnitud (no
medida: no se ha ejecutado preparación ni publicación alguna):
renombrado con pins de lib, licencias/readmes y verificación del
grafo ≈ 1–2 días tras el desbloqueo; recurrente por release, bump
coordinado + dry-run en orden de grafo ≈ minutos–decenas de
minutos si entra como etapa del pipeline, más el compromiso
permanente de compatibilidad semver pública que hoy no existe.
Hasta entonces, el estado correcto es este draft: ni renombrado a
medias ni paquete publicado «por si acaso», y el binario y la web
siguen exactamente igual (§2.1, §6–§9).

Lo no verificado: ningún build de verificación completo
(`cargo publish --dry-run` sin `--no-verify`, es decir, compilación
desde el paquete) se ha ejecutado — los resultados de arriba prueban
empaquetado y resolución de índice, no compilación; la compilación
nativa/docs.rs de los crates orientados a wasm (`editor-wasm`,
`editor-bevy`, `editor-storage-web`) no se ha probado en esta
evaluación (solo `js-sys` suelto, que compila en nativo); el efecto
de las *dev-deps* por `path` sin `version` sobre el empaquetado no
está probado (el dry-run de sus crates aborta antes, resolviendo
las dependencias normales); la demanda fuera de GitHub/el repo
(foros, correo, buscadores del registro) no se ha sondeado; la
existencia de cuenta/token del operador no consta en el repo ni se
ha verificado contra la API (sin credenciales); el sondeo de
nombres es una foto del 2026-12-27 y un 404 no reserva ningún
nombre; el texto íntegro de `/tmp/r14/propuestas.md#DIST-16` no era
accesible desde el entorno de esta evaluación (el texto aplicado
es el de la descripción de TASK-535, que lo cita); los costes son
estimación, no medición.
