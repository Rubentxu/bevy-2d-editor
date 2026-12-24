# Auditoría de seguridad y rendimiento — Bevy2D (2026-12-24)

Alcance: HEAD `7658822` (sobre `8c76389`). Método: lectura directa de código en
`editor-application` (sandbox/Code Mode/MCP/CLI), `ai-proxy`, `editor-wasm`,
`editor-bevy` (rig runtime, operación/historiales) y `editor-storage-web`;
los documentos solo contrastan afirmaciones. Sin builds; los tamaños de
artefactos son los ya presentes en el árbol. Severidades: Alta / Media / Baja.

Verificado correcto (sin hallazgo): sandbox fail-closed sin provider
(`crates/editor-application/src/extension/generator/sandbox.rs:385`), canal de
artefacto separado de stdout con validación host de SHA-256/tamaño/atribución
(`sandbox.rs:149`), egress `deny` y `env: {}` al crear el sandbox
(`crates/editor-application/src/bin/editor-code-mode.rs:1988`), bridge con
allowlist + confinamiento de rutas + presupuesto de llamadas host-side
(`editor-code-mode.rs:1411`), caps MCP de 1 MiB (save) y 8 MiB (replay) con
paginación (`crates/editor-application/src/bin/editor-mcp-server.rs:108`),
proxy IA con sesión obligatoria, presupuestos reservados antes de llamar,
redacción del secreto en errores y guard de `Host` local
(`crates/ai-proxy/src/session.rs:187`, `crates/ai-proxy/src/openai/client.rs:16`,
`crates/ai-proxy/src/server.rs:50`), y checks Plugin/Importer en la aprobación
WASM sobre las ops reales (`crates/editor-wasm/src/lib.rs:702`).

## Seguridad

| Severidad | Hallazgo | Evidencia | Arreglo propuesto |
|---|---|---|---|
| Alta | Escape por symlink en el store nativo: `resolve()` rechaza `..` y absolutos pero nunca canonicaliza; un proyecto no confiable con un symlink interior permite leer/escribir fuera de la raíz vía paths lógicos (p. ej. `asset.open`, `scene.save`) | `crates/editor-application/src/adapters/filesystem.rs:237` | Canonicalizar en `resolve()` (destino o padre) y exigir `starts_with(root)`; test con symlink |
| Media | `AppConfig` deriva `Debug` con la API key en campo público: mismo patrón que TASK-261 corrigió en `SandboxConfig`, aquí sigue latente (hoy ningún `{:?}` lo imprime en `src`) | `crates/ai-proxy/src/config.rs:81` | `Debug` manual con `<redacted>`, como `sandbox.rs:250` |
| Media | La API key de OpenSandbox viaja por argv (`--opensandbox-api-key=…`), visible en `/proc` para procesos del mismo usuario; el `Cli` además deriva `Debug` con ese campo | `crates/editor-application/src/extension/generator/sandbox.rs:443`; `editor-code-mode.rs:240` | Pasar la clave por env del hijo (el harness ya la lee de `EDITOR_CODEMODE_OPENSANDBOX_API_KEY`) y redactar el `Debug` |
| Media | La URL del provider de Code Mode solo exige `http://`, no loopback: la clave puede enviarse en claro a cualquier host `http` | `editor-code-mode.rs:345` (contraste: `crates/ai-proxy/src/config.rs:386` sí exige loopback) | Exigir host loopback salvo opt-in explícito |
| Baja | Gate `--read-only` de MCP fail-open: si un tool no tiene passport en la derivación, se ejecuta igual (hoy la derivación cubre todo; una regresión de catálogo abriría escritura) | `editor-mcp-server.rs:1070` | Sin passport en modo read-only ⇒ `permission_denied` |
| Baja | El bridge WASM no autentica al caller: el JS de la página declara `extension_id`/`origin`/`actor` y puede impersonar otra extensión registrada; lo contiene la aprobación humana y los checks al aprobar | `editor-wasm/src/lib.rs:1189`, `:1142`, `:240` (checks en `:702`) | Handle opaco ligado al registro en vez de id declarado |
| Baja | Proxy IA: `OPENAI_BASE_URL` admite `http://` (clave en claro hacia una base no-loopback); fallback de token de sesión xorshift predecible si falla `/dev/urandom` | `crates/ai-proxy/src/config.rs:240`; `crates/ai-proxy/src/session.rs:109` | Exigir `https` salvo loopback; usar `getrandom` también en el fallback |
| Baja | `TempBundle` en `/tmp` compartido con nombre predecible (pid+contador+nanos) y `create_dir_all` sin `O_EXCL`: un symlink pre-plantado redirige la escritura del bundle | `sandbox.rs:298` | Crear el dir con modo `0700` y fallo si ya existe |
| Baja | Residual declarado: MCP stdio sin identidad por caller (`required_permission` es advisory; manda el confinamiento a `--project-dir`) y allowlist por defecto de Code Mode incluye tools `external-write` | `editor-mcp-server.rs:61`; `editor-code-mode.rs:230` | Mantener la declaración; valorar allowlist mínima para programas no confiables |

## Rendimiento

| Severidad | Hallazgo | Evidencia | Arreglo propuesto |
|---|---|---|---|
| Alta | El WASM servido es build `--dev` (284 MB), no release optimizado; además `wasm-opt = false` | `frontend/package.json:7`; artefacto `frontend/src/wasm/editor_application_bg.wasm` (284 MB); `crates/editor-bevy/Cargo.toml:13` | Build release + `wasm-opt -Oz` y presupuesto de tamaño en CI |
| Media | Clone profundo del documento por frame en la preview de rig: `snapshot_active_doc()` clona antes de llamar a `sync_rig_studio`, anulando en la práctica el guard TASK-270 (el propio módulo lo reconoce) | `crates/editor-bevy/src/rig_runtime.rs:1050` y `:75`; `crates/editor-bevy/src/scene_session.rs:258` | Comparar por token de revisión y acceder por referencia sin clonar |
| Media | Reconciliación de rig O(n²) en instancias (`find`/`any` anidados), comparación de definición completa por instancia aunque compartan definición, y `deform_mesh`/`evaluate_slots` pagados dos veces (preflight + apply) | `rig_runtime.rs:668`, `:585`, `:309` vs `:421` | Índices `id → instancia/definición`; cachear la comparación por definición; reutilizar el preflight |
| Baja | `OperationLog`: expulsión con `remove(0)` O(n) al llegar al cap y `undo`/`redo` devuelven el documento clonado entero; ≥6 familias × 1000 entradas con payloads completos acotan la memoria solo por conteo | `crates/editor-model/src/operation_log.rs:195` y `:218` | `VecDeque::pop_front`; no devolver snapshot completo en undo/redo |
| Baja | `BudgetTracker.per_session` nunca expulsa entradas: crece sin cota con el churn de sesiones (el cap de 4096 es del `SessionStore`, no del tracker) | `crates/ai-proxy/src/session.rs:157` | Podar la entrada al expirar la sesión o al emitir una nueva |
| Baja | Atlas: la poda de MaxRects es O(F²) por placement (y `ContactPoint` suma O(P) por candidato); BitmapOccupancy escanea la rejilla por ítem (cap 64M celdas por hoja) | `crates/editor-model/src/atlas.rs:1188`, `:1415` | Poda incremental o límite de free-rects; cota de ítems por hoja |
| Baja | OPFS: cada escritura duplica los bytes (espejo + cola pendiente) y la cola no tiene cota si no se hace flush; la hidratación carga todo el proyecto (diferido ADR-0033) | `crates/editor-storage-web/src/opfs_core.rs:93` y `:463` | Mover los bytes a la cola y referenciarlos desde el espejo; cap de cola con error |
| Baja | El presupuesto temporal acumulado de experimentos está desactivado por defecto (`0` = ilimitado) pese a existir el mecanismo (TASK-266) | `crates/editor-application/src/experiments.rs:195` y `:1375` | Default finito para `max_accumulated_run_ms` |

## Mejoras laterales de mayor valor/coste

1. `Debug` manual en `AppConfig` (≈10 líneas, patrón ya probado en `SandboxConfig`).
2. Clave de OpenSandbox por env en vez de argv en `sandbox.rs` (2 líneas).
3. Gate read-only de MCP fail-closed ante passport ausente (3 líneas).
4. Exigir loopback en `ProviderConfig::resolve` reutilizando `IpAddr::is_loopback`.
5. Publicar el WASM en release con `wasm-opt` y gate de tamaño (cambia `--dev` en CI).
6. `VecDeque` en `OperationLog::_record` y poda del `BudgetTracker` al emitir sesión.
7. Test de regresión con symlink en `FilesystemProjectStore` junto al arreglo Alta.
