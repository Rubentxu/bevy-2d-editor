# TASK-55 — Spike de límites de identidad de extensiones y proxy local (A08)

- **Fecha**: 2026-12-13. **Rama**: `task-55-spike-identity` (base `origin/main` `d8d889e`).
- **Naturaleza**: spike de seguridad acotado con pruebas adversariales aisladas
  y reproducibles en local. No es un sistema IAM ni una feature.
- **Pregunta**: ¿basta el estado actual (Principal tipado sin autenticación +
  proxy IA en loopback sin auth) para el alcance local, o hace falta endurecer
  identidad de extensiones y/o proxy?

## Decisión: ADAPT (acotado)

| Superficie | Veredicto | Motivo decisivo |
|---|---|---|
| Principal (página/WASM) | **KEEP_AS_IS hoy** | El cruce de tipos está bloqueado y probado; la suplantación mismo-tipo exige script en el origen del editor, que ya es el TCB (puede enviar y aprobar como `user` directamente). No existe runtime de plugins de terceros en producción que explotarla. |
| Proxy local IA (`crates/ai-proxy`) | **ADAPT** | Loopback real y drive-by web bloqueado por defecto, pero sin auth, sin rechazo server-side de `Origin`/`Host`, límite de tamaño solo implícito y sin cuota: cualquier proceso local quema la cuota OpenAI del operador. Endurecimiento server-side mínimo, sin tocar UI. |
| Mock de tests (`mock-ai-proxy.mjs`) | **KEEP_AS_IS** + higiene | Fixture sin secretos ni respuestas reales; solo escuha en todas las interfaces durante runs de Playwright. Higiene de una línea en un slice futuro. |

**Sin cambio de código de producción en este spike.** La evaluación pedida
para aplicar un fix inmediato era un agujero trivialmente explotable en el
alcance local por defecto: no se demostró tal agujero (ver amenazas). Los dos
vectores que sí quedaron demostrados exigen precondiciones de confianza ya
alta —script ejecutándose en el origen del editor— o ejecución local en la
máquina del operador —proceso local contra el proxy—, y las protecciones
correctas son slices separados (aislamiento de plugins) o de endurecimiento
acotado (proxy), no un parche apresurado. El diseño mínimo de capability
token queda documentado como propuesta gateada, no implementada.

### Justificación en una frase por alternativa

- **KEEP_AS_IS (Principal)**: autenticar dentro del mismo realm no separa
  nada — un emisor de tokens alcanzable desde `window` es auto-emitido por el
  suplantador; la separación real es aislamiento de realm, que hoy no tiene
  consumidor (no hay plugins de terceros en producción).
- **ADAPT (proxy)**: axum/tower-http ya están en el árbol; aplicar la
  allowlist también server-side, cerrar el fallback `Any` y explicitar el
  límite de body son cambios pequeños y verificables sin dependencias nuevas.
- **ADOPT**: ninguna pieza existente resuelve identidad de caller en página
  ni auth de proxy sin sobrediseñar; no se adopta nada nuevo.
- **DEFER (token de capacidad)**: correcto pero prematuro; se difiere al
  slice que introduzca plugins de terceros, con el diseño mínimo ya fijado.

## Qué existe hoy (verificado en código, no en intención)

### 1. Página / WASM: Principal tipado, validación de forma sin autenticación

- **`Principal` (TASK-22)** en `crates/editor-model/src/principal.rs`: ADT
  cerrado (`User`/`Agent`/`System`/`Extension`/`Importer`) con parser estricto
  único. `parse_for_origin` exige acuerdo de tipo entre `ChangeOrigin`
  declarado y actor: `Human`+`extension:<id>` y `Plugin`+`user` se rechazan.
  Ids malformados o lookalikes (`Extension:<id>`, espacios, `a:b`, `a..b`,
  vacío) se rechazan. El propio doc del módulo declara el límite honesto:
  parsear valida *forma*, no autentica al caller; no existe emisión de
  tokens/grants en `editor-model`/`editor-application`/`editor-bevy`/
  `editor-wasm`.
- **Submit seam** `submit_pending_change_set`
  (`crates/editor-wasm/src/lib.rs`): exige origen canónico y llama a
  `validate_pending_principal` (`parse_for_origin`) *antes* de almacenar el
  pending ChangeSet. Única excepción legacy:
  `RuntimeApplyBack`+`runtime:apply-back` (productor Rust interno), sin
  standing privilegiado. Expuesto en producción como
  `window.submit_pending_change_set` (`frontend/src/engine-bridge.ts`).
- **Submit de plugin** `submit_plugin_change_set_wasm(extension_id, json)`:
  valida la forma del id pelado con `Principal::extension`, sobrescribe
  origin/actor con el principal tipado y almacena. El caller page aporta
  *ambos* valores; no hay identidad de caller en la API. En frontend solo se
  expone tras `window.__editorTest__.submitPluginChangeSet`, y
  `__editorTest__` solo existe en builds DEV/test (`import.meta.env.DEV`);
  en producción ese namespace es `undefined`.
- **Aprobación**: `approve_selected_ops_impl` re-parsea el actor almacenado y
  aplica `check_plugin_permission` / `check_importer_permission`
  (`crates/editor-application/src/transaction.rs`, ADR-0040/0041): fail-closed
  por tipo, exige manifiesto registrado y permiso por área/scope sobre los
  recursos derivados de las ops reales. Un rechazo restaura el pending
  intacto y no muta nada. `window.approve_*` también es top-level en
  producción (lo usa el ChangeWorkbench): cualquier script del origen puede
  aprobar, no solo un click humano.
- **Dispatch directo** (`crates/editor-bevy/src/lib.rs`,
  `dispatch_command_via_kernel`): deriva el origen de
  `metadata.authorship` con el mismo parser único. Solo un
  `extension:<id>` estrictamente válido da origen `Plugin` (y exige registro
  si el registry está inicializado; si no está inicializado, permite por
  fail-open de desarrollo — la aprobación sigue siendo fail-closed).
  Lookalikes privilegiados malformados se rechazan; labels peladas legacy
  (`keyboard`, `runtime:apply-back`) caen a baseline `Human` sin ganar
  standing.
- **Registro**: `register_extension_wasm` existe en WASM pero **no** está
  puenteado a `window` en `engine-bridge.ts` (verificado por búsqueda): hoy
  nadie registra extensiones desde JS; los builtins nacen en
  `ExtensionRegistry::with_builtins()` en el composition root.
  `register_importer_wasm` sí está puenteado, pero solo acepta ids builtin
  con implementación real (`builtin.aseprite`/`ldtk`/`tiled`); ids custom se
  rechazan con error tipado (TASK-39).
- **Resultado neto**: la identidad efectiva en página es *declarada*, no
  *probada*. La pregunta de seguridad no es si el string se puede declarar
  (sí, trivialmente) sino qué gana quien lo declara: ver amenazas.

### 2. Proxy local IA: loopback real, sin auth, CORS como única barrera web

- **Bind**: `main.rs` escucha `([127,0,0,1], config.port)`; puerto por
  defecto 11435 (`crates/ai-proxy/src/config.rs`). Arranca solo con
  `OPENAI_API_KEY` en entorno (clave nunca desde el navegador, coherente con
  `SECURITY.md`).
- **Rutas** (`server.rs`): `GET /v1/health`, `POST /v1/propose`. Sin capa de
  autenticación: no se lee `Authorization` ni ningún secreto compartido en
  ninguna ruta. El único `Authorization` del crate es el saliente hacia
  OpenAI (`openai/client.rs`).
- **CORS**: allowlist `ALLOWED_ORIGINS` (default `http://localhost:5173`),
  métodos y headers `Any`. Si la lista queda vacía tras parsear (todos los
  orígenes inválidos como `HeaderValue`), el fallback es
  `AllowOrigin::any()` — footgun latente leído en código, no disparado en
  vivo (ningún valor de entorno práctico lo vacía; ver NOT_RUN).
- **Tamaño**: no hay `DefaultBodyLimit` configurado en el router; rige el
  default del extractor `Json` de axum (2 MiB). Funciona (413 probado) pero
  la política es implícita, no declarada.
- **Cuota/coste**: sin rate limit ni límite de concurrencia (probado: 30/30
  llegan al handler). El coste por petición está acotado por
  `TOKEN_THRESHOLD` (default 10000 tokens; el contexto se trunca server-side
  antes de llamar a OpenAI). Cada petición válida llega a
  `propose_commands` (orden en `propose_handler`: validar → schemas →
  contexto → llamada OpenAI), así que el abuso de coste es lineal en
  peticiones hasta agotar cuota/clave del operador.
- **Contenido**: el extractor `Json` exige `application/json` (415 en caso
  contrario, probado), lo que bloquea el `fetch` simple cross-origin sin
  preflight (p. ej. `text/plain`). Las respuestas son propuestas para el
  contexto que el propio caller envía; el proxy no lee OPFS ni disco. Los
  comandos prohibidos para la IA se filtran server-side
  (`filter_forbidden_commands`) y la aplicación real sigue pasando por el
  editor.
- **Cliente frontend**: `fetchPropose` (`frontend/src/services/ai-assistant.ts`)
  hace POST sin credencial alguna; URL desde `ai-settings.json` en OPFS
  (default `http://localhost:11435`) o override `window.__aiProxyUrlOverride`.

### 3. Mock de Playwright: fixture de test, no el proxy real

- `frontend/tests/fixtures/mock-ai-proxy.mjs`: `server.listen(PORT)` **sin
  host** → escucha en todas las interfaces (IPv6 dual-stack `::`, probado),
  `Access-Control-Allow-Origin: *`, sin auth ni límite de tamaño (concatena
  el body sin cota en memoria). Respuestas canned por patrón de prompt; sin
  clave ni red externa. Puerto 11436 en los runs de Playwright. Es superficie
  de test en la máquina de desarrollo, no de producción.

## Modelo de amenazas concreto (sin exposición remota inventada)

No hay listener remoto en ninguna superficie: WASM vive en el realm de la
página y persiste en OPFS (aislado por origen, `SECURITY.md`); el proxy real
escucha solo en `127.0.0.1` (probado en vivo). Todo actor dañino debe estar
ya *dentro* de una de estas fronteras:

| Actor | Superficie | Ataque concreto | Precondición | Impacto real | Estado hoy |
|---|---|---|---|---|---|
| Script en el origen del editor (XSS, dependencia comprometida, código same-origin) | `submit_pending_change_set`, `window.approve_*`, dispatch | Declarar `extension:builtin.logic-bricks.controllers` (privilegiado) en vez de un id débil; auto-aprobar con `approve_selected_ops`; falsificar atribución en historial | Ejecutar JS en el origen: ya es el TCB completo del editor | Lavado de permisos entre extensiones y auditoría falsa sobre datos del proyecto en OPFS; sin acceso al SO (sandbox WASM) | **Confirmado** (sonda Principal): el gate distingue permisos *por id declarado*, no por caller |
| Plugin de terceros *futuro* cargado in-realm | Mismo que arriba | Un plugin débil se presenta como builtin fuerte y obtiene su manifiesto en aprobación | Que un slice futuro cargue código de terceros en el realm del editor sin aislamiento | Escalada de privilegio trivial entre extensiones | **Latente**: hoy no hay runtime de terceros (`submitPluginChangeSet` DEV-only, `register_extension_wasm` sin puente, builtins en WASM) |
| Extensión de navegador (content script, mundo aislado) | Puente página↔extensión | Llamar a los submit del editor | Que la página exponga un puente `postMessage`/eventos para submit (hoy no existe para esta superficie) | Equivalente al actor de página si el puente no valida origen | **No expuesta**: sin puente, el mundo aislado no alcanza `window.*` del editor |
| Cualquier proceso local (otra app, malware ya local, otro usuario en máquina compartida) | `POST /v1/propose` sin auth | Bucles de propuestas válidas contra la clave del operador | Proxy en marcha en la máquina; saber puerto (11435 por defecto, escaneable) | Abuso de coste/cuota OpenAI; coste por petición acotado por `TOKEN_THRESHOLD` | **Confirmado**: handler alcanzado sin credencial; 30/30 sin throttle |
| Sitio web drive-by (otro origen) en el navegador de la víctima | `fetch` a `localhost:11435` | Quemar cuota ajena desde el navegador | Proxy en marcha y víctima visitando el sitio | Idem coste, sin tocar la máquina | **Bloqueado por defecto**: JSON exige preflight y el origen ajeno no está en allowlist (sin ACAO); petición simple `text/plain` muere con 415 en el extractor |
| DNS rebinding contra loopback | Mismo fetch | Servir página que rebinde su DNS a `127.0.0.1` y hable con el proxy como same-origin | Rebinding clásico en dos fases | Mismo coste si llegara a pasar preflight | **Mitigado hoy** por el mismo preflight CORS + 415; el proxy no valida `Host` (defensa en profundidad recomendada, no explotado en vivo: NOT_RUN) |
| Atacante en red local/remoto | Proxy | Conexión TCP entrante | — | — | **Sin superficie**: bind loopback probado (`127.0.0.1` únicamente); el mock sí escucha en `::`, pero es fixture de test sin secretos |

Lectura conjunta: el modelo actual es *single-user local confiado*. Dentro de
ese modelo, el Principal tipado ya separó lo separable sin autenticación
(forma, tipo, registro, permiso por id declarado, re-chequeo en aprobación
con recursos reales) y el proxy queda correctamente cerrado a la red y a la
web ajena por defecto. Los huecos reales son de *grano fino local*: atribución
falsificable entre extensiones builtins para quien ya está dentro, y cuota IA
gastable por cualquier proceso local. Ninguno es exposición remota.

## Evidencia adversarial (reproducible, local, sin APIs reales)

Artefactos en `/tmp/task55-poc/` (fuera del repo, reutilizables):

- `principal-probe/` — binario Rust contra los crates del worktree vía path
  deps que ejerce exactamente las funciones que invocan los seams WASM.
- `proxy_probe.py` — arranca el binario real `ai-proxy` con clave dummy en
  `127.0.0.1:11499` y sondea la capa HTTP. Los bodies que pasarían validación
  **no** se envían nunca (llegarían a OpenAI); los probes usan cuerpos
  inválidos que paran en la validación del handler, suficiente para probar
  qué chequea (o no) la capa HTTP.
- `mock_probe.py` — ídem para el mock de Playwright en puerto 11498.
- `cors_debug.py` — volcado crudo de cabeceras para el diagnóstico CORS.

Comandos:

```bash
bld rust cargo test -p editor-model --test principal_parse \
  -p editor-application --test transaction_principal_permission
bld rust cargo test -p ai-proxy
CARGO_TARGET_DIR=/tmp/task55-poc/principal-probe/target \
  cargo run --offline --manifest-path /tmp/task55-poc/principal-probe/Cargo.toml
bld rust cargo build -p ai-proxy   # binario en el target dir de cargo
python3 /tmp/task55-poc/proxy_probe.py
python3 /tmp/task55-poc/mock_probe.py
```

### Resultados

**Tests existentes (repo): PASS.** `principal_parse` 8/8,
`transaction_principal_permission` 5/5, `ai-proxy` en verde (salida completa
exit 0; integración 14/14).

**Sonda Principal (9/9 expectativas):**

- PASS — cruce de tipos bloqueado: `Human` + `extension:builtin.logic-bricks.controllers`
  → `Err(OriginMismatch)`; `Plugin` + `user` → `Err`.
- PASS — **suplantación mismo-tipo confirmada**: `Plugin` +
  `extension:builtin.logic-bricks.controllers` parsea y
  `check_plugin_permission` concede `Ok(())` sin que exista entrada de
  identidad de caller que distinguir. El mismo caller declarando
  `builtin.logic-recipes` es denegado: el gate diferencia por id *declarado*,
  luego la suplantación consiste en elegir qué id declarar.
- PASS — claim `Human`+`user` trivial para cualquier caller bien formado
  (baseline sin privilegio extra: todo sigue pasando por aprobación/dispatch).
- PASS — suplantación `Importer`+`importer:builtin.aseprite` parsea y
  autoriza igual que el extension.
- PASS — lookalike `Extension:<id>` rechazado; id no registrado
  (`com.unknown.extension`) denegado en permiso aunque bien formado.

**Sonda proxy real (9/9 expectativas):**

- PASS — bind solo loopback: listen `['127.0.0.1']`.
- PASS — `GET /v1/health` sin credencial → 200.
- PASS — **sin auth**: POST sin `Authorization` ni `Origin` alcanza el
  handler (400 `missing required field: 'prompt'`, nunca 401/403): no hay
  autenticación de llamada local.
- PASS — origen ajeno (`https://evil.example`): el server **no rechaza**
  (400 del handler); la respuesta no lleva ACAO para ese origen → un
  navegador ajeno no puede leer la respuesta ni pasar el preflight JSON, pero
  un caller no-navegador no encuentra barrera server-side.
- PASS — petición simple `text/plain` (sin preflight) → 415 del extractor
  `Json`: vector CSRF simple cerrado por el extractor, no por CORS.
- PASS — body de 3 MiB → 413 (límite por defecto de axum; efectivo pero no
  declarado en código).
- PASS — **sin cuota**: 30 POST rápidos sin credencial, 30 respuestas 400 del
  handler, cero 429.
- PASS — flujo legítimo intacto: preflight desde `http://localhost:5173`
  (default) → 200 con `access-control-allow-origin: http://localhost:5173`;
  POST con ese origen → 400 de validación *con* ACAO. (Primer run de la
  sonda falló esta comprobación por buscar cabeceras case-sensitive
  —axum emite minúsculas—; corregida la sonda, el comportamiento real es el
  correcto. `cors_debug.py` conserva el volcado.)

**Sonda mock (3/3 expectativas):**

- PASS — escucha en todas las interfaces: IPv6 `::` (dual-stack), sin
  entrada en tabla IPv4 porque Node enlaza IPv6.
- PASS — POST cross-origin sin credencial → 200 canned con `ACAO: *`.

### No ejecutado (honesto)

- **NOT_RUN** — `/v1/propose` válido end-to-end contra OpenAI real: fuera de
  alcance por diseño (sin APIs externas reales; clave dummy). La ruta de
  coste queda probada por orden de código (`validate` OK → schemas → contexto
  truncado → `propose_commands`) más el alcance del handler sin auth.
- **NOT_RUN** — drive-by/rebinding desde un navegador real: sin navegador en
  la máquina del spike; la conclusión se infiere de las sondas HTTP
  (415 + sin ACAO ajeno) y del código CORS, no de un exploit en browser.
- **NOT_RUN** — disparo live del fallback `AllowOrigin::any()` con
  `ALLOWED_ORIGINS` vacío/inválido: no se encontró valor de entorno práctico
  que vacíe la lista tras el parseo `HeaderValue`; evidencia solo de lectura
  de código (`server.rs`).

## Capability token: diseño mínimo (propuesta, NO implementado)

Solo tiene sentido junto al aislamiento que hoy no existe: un token que el
caller puede leer de `window` no separa a ningún caller del mismo realm.
Diseño gateado al slice que introduzca plugins de terceros:

1. **Quién emite**: el host fuera del realm del plugin (composition root que
   registra la extensión hoy —`EditorSession::with_builtins` / futuro plugin
   host en worker o iframe padre—), nunca una función alcanzable desde el
   realm del plugin.
2. **Qué es**: secreto opaco aleatorio por (sesión, `ExtensionId`), generado al
   registrar; el host guarda solo su hash junto al manifiesto. Re-registrar
   rota; desregistrar revoca.
3. **Dónde se verifica**: en el seam de submit, tras `parse_for_origin` y
   antes de almacenar el pending ChangeSet: el token presentado debe
   corresponder al registrado para el `Principal::Extension(id)` declarado.
   La aprobación no cambia (`check_plugin_permission` sigue re-chequeando
   manifiesto y recursos). Idem para `Importer` si alguna vez hay importers
   de terceros registrables.
4. **Cómo llega al plugin legítimo**: por el canal del host que lo carga
   (loader/worker), jamás como global legible en página compartida.
5. **Compatibilidad**: builtins in-WASM reciben su token del host en proceso,
   sin pasar por `window`. El puente de tests no se rompe: `__editorTest__`
   ya es DEV-only; en DEV el namespace puede obtener el token de un helper
   del host compilado solo para test, o el seam acepta bypass limitado a
   `cfg(dev)` — en producción ese camino no existe. Las extensiones
   legítimas actuales (builtins) no cambian de comportamiento observable.

**Gate de adopción**: ningún slice que cargue código de terceros en el realm
del editor se implementa sin aislamiento (realm/worker/iframe separado +
puente que valida emisor) y este token en el puente. Hasta entonces,
mantener `submitPluginChangeSet` DEV-only y `register_extension_wasm` sin
puente a `window` (la superficie actual ya cumple ambas).

## Slice mínimo recomendado (NO implementado)

En orden; 1 evita el gasto por proceso local casual sin romper el flujo
legítimo, 2 es opcional según entorno del operador, 3 es gate futuro:

1. **Endurecer `ai-proxy` server-side (ADAPT, sin tocar UI)**:
   - Rechazar peticiones con `Origin` presente y no allowlisted (403) antes
     del handler, reutilizando la misma lista `ALLOWED_ORIGINS`; `Origin`
     ausente (caller no-navegador local) sigue gobernado por el resto de
     capas. Esto cierra el estado «el server no rechaza» probado en la sonda
     para cualquier cliente que sí envíe `Origin`.
   - Validar `Host` ∈ {`127.0.0.1`, `localhost`} (+ puerto), defensa en
     profundidad anti-rebinding si CORS se afloja en el futuro.
   - Eliminar el fallback `AllowOrigin::any()`: lista vacía = denegar
     cross-origin (fail-closed), no permitir todo.
   - Declarar el límite de body explícito (`DefaultBodyLimit`, 2 MiB o el
     valor que fije el contrato) en vez de depender del default del extractor.
   - Tests `tower::oneshot` en el patrón existente de `ai-proxy`: origen
     ajeno 403, `Host` ajeno 403, preflight legítimo sigue 200, oversized 413.
2. **Coste (opcional, decidir por entorno)**: secreto compartido
   `PROXY_TOKEN` en entorno del proxy, exigido como header si está definido
   (401 sin él), cableado en `fetchPropose` + campo en `ai-settings`. El
   token en OPFS solo lo lee el origen del editor (ya confiado); su valor es
   excluir procesos locales casuales y otros orígenes, no scripts same-origin.
   Alternativa/complemento sin credenciales: semáforo de concurrencia bajo
   en el handler. No implementar ambos sin evidencia de abuso real.
3. **Plugins de terceros (DEFER con gate)**: sin cambios hoy. Al primer slice
   de runtime de terceros: aislamiento + capability token según diseño
   arriba, presentado como slice propio con sus tests adversariales
   (reutilizar las sondas de este spike como tests del seam).
4. **Higiene fixture (una línea, slice propio si se toca)**: enlazar
   `mock-ai-proxy.mjs` a `127.0.0.1` en vez de todas las interfaces.

## Verificación de este spike (resumen PASS/FAIL/NOT_RUN)

| Comprobación | Resultado |
|---|---|
| Cruce de tipos (`Human`↔`extension`, `Plugin`↔`user`) rechazado | PASS (tests repo + sonda) |
| Lookalikes/malformados e ids no registrados rechazados | PASS |
| Suplantación mismo-tipo de builtin privilegiado/importer | **Confirmada** (propiedad de seguridad ausente por diseño TASK-22; impacto acotado al TCB de página) |
| Proxy: bind solo `127.0.0.1` | PASS en vivo |
| Proxy: auth de llamada local | **Ausente, confirmado** (handler sin credencial; sin 401/403) |
| Proxy: `Origin` ajeno rechazado server-side | **No** (handler alcanzado; solo CORS sin ACAO protege al navegador) |
| Proxy: `Content-Type` simple-request cerrado | PASS (415) |
| Proxy: tamaño acotado | PASS (413; límite implícito, no declarado) |
| Proxy: cuota/rate | **Ausente, confirmado** (30/30 al handler, cero 429) |
| Proxy: flujo CORS legítimo (`localhost:5173`) | PASS |
| Mock: bind todas las interfaces + `ACAO *` sin auth | Confirmado (fixture de test) |
| `/v1/propose` válido vs OpenAI real | **NOT_RUN** por diseño (sin APIs reales) |
| Drive-by/rebinding en navegador real | **NOT_RUN** (inferido de sondas HTTP + código) |
| Fallback CORS `Any` en vivo | **NOT_RUN** (solo lectura de código) |

Sin commit, sin push y sin tocar `backlog/`, según lo pedido: este documento
y las sondas en `/tmp/task55-poc/` quedan para revisión.

