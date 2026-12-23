# Asset Factory (TASK-228, C22)

Provider-backed asset generation with explicit human approval
before anything is published. Library core:
`crates/editor-application/src/extension/asset_factory.rs`;
tests: `crates/editor-application/tests/asset_factory.rs`.

## Flow

1. `asset-generate` (or `AssetFactory::generate`) asks a provider
   for candidate bytes. The candidate lands in **pending** state
   with full provenance (provider, model/version, prompt, seed,
   effective parameters, art profile + version, declared license,
   author, timestamp). Generation never publishes.
2. `asset-approve` publishes the pending candidate atomically
   through the existing C02 recipe registry. Re-approval to the
   same derivative re-fingerprints from the new provenance, so a
   profile change changes the fingerprint. A failed approval
   (e.g. revision conflict) leaves the previously published
   artifact byte-for-byte intact.
3. `asset-reject --reason` records reviewer + reason; rejection
   is terminal.
4. `asset-import-batch --input-dir <dir>` imports existing files
   as pending candidates. Kind is inferred from the extension
   (`.png/.jpg/.webp/.bmp` image, `.wav/.ogg/.mp3/.flac` audio,
   `.gif/.apng` animation). Content-hash duplicates alias the
   first candidate instead of storing a copy. The report carries
   processed/created/duplicates/errors with per-entry causes.

## Providers

| id | class | notes |
|---|---|---|
| `fake.image` / `fake.audio` / `fake.animation` | fake | Deterministic offline bytes from seed+prompt+params. Audio renders the shipped C20 synth (`gen.audio.synth` pipeline) as real WAV. |
| `procedural.image` / `procedural.audio` / `procedural.animation` | procedural | Same offline generators; the declared target of the offline fallback policy. |
| `http.image` | http (real) | Generic JSON-over-HTTP client. Registered only when `ASSET_FACTORY_HTTP_URL` is set (see below). |
| `batch-import` | batch-import | Provenance class for imported files; not a generative provider. |

Budgets: per-provider `timeout_ms` + `max_output_bytes` per run
plus optional per-period call/byte ceilings enforced by the
factory ledger before dispatch (the ai-proxy TASK-199 budget
model, per provider id). Cancellation is cooperative via the C09
`CancellationToken` between generation steps.

## Real HTTP provider configuration (placeholders only)

The real provider is configured entirely from the process
environment — never from project files, CLI arguments or
serialized state:

```sh
# Endpoint the JSON request is POSTed to (loopback example for a
# local ComfyUI shim; replace with your authorized endpoint):
export ASSET_FACTORY_HTTP_URL="http://127.0.0.1:8188/prompt"

# Name of the env var holding the credential (default:
# ASSET_FACTORY_API_KEY). The value never enters the repo, the
# project store, candidates, logs or error messages:
export ASSET_FACTORY_CREDENTIAL_ENV="ASSET_FACTORY_API_KEY"
export ASSET_FACTORY_API_KEY=""   # set locally, outside the repo

# Optional configured model label used when the endpoint does
# not report one:
export ASSET_FACTORY_HTTP_MODEL=""

# Optional offline degradation policy:
#   unset / anything else  -> fail-closed typed errors
#   fallback-procedural    -> degrade to procedural.<kind>,
#                             provenance-flagged fallback_used
export ASSET_FACTORY_OFFLINE_POLICY="fallback-procedural"
```

Wire contract: POST `{"kind","prompt","seed","parameters"}` JSON
with `Authorization: Bearer <secret>` when a credential resolves.
A 2xx response is JSON with `data_base64` (preferred), `data_hex`
or string `data`, plus optional `model`/`model_version` — or a
raw body whose bytes are the candidate. `http://` endpoints work
through the built-in std transport; `https://` requires injecting
a TLS `HttpTransport` (typed error otherwise). Library users may
instead pass `CredentialRef::File { path }` pointing outside the
repo.

## Environment probe (2026-12-23, development machine)

- ComfyUI: not listening on 8188/8000/7860 (connection refused);
  no `comfy` binary and no `~/ComfyUI` checkout (only a stale
  `~/.config/comfy-cli` config dir). Ports 8080/18080 belong to
  unrelated local applications.
- No provider endpoint or API-key environment variable was
  configured. The live call against a real third-party endpoint
  is therefore **NOT_RUN**; the client is exercised end-to-end
  against a loopback mock server in the integration tests
  (credential on the wire, absent from every serialized payload).

## Surfaces

- Implemented: library API, CLI (`asset-provider-list`,
  `asset-candidate-list`, `asset-generate`, `asset-approve`,
  `asset-reject`, `asset-import-batch`) and SDK through the
  shared scene-CLI dispatch.
- **NOT_RUN**: GUI (no candidate-review panel seam yet), DSL,
  WebMCP, MCP and Code Mode catalog entries (inventory/passport
  wiring in `editor-protocol` deliberately not half-added; the
  CLI commands above are the exact dispatch a future catalog
  entry would reuse).
