---
id: TASK-55
title: >-
  Investigar límites de identidad de extensiones y proxy local sin sobrediseñar
  IAM
status: Done
assignee: []
created_date: '2026-12-12T23:24:29Z'
updated_date: '2026-12-25T09:19:08Z'
labels:
  - area:rust
  - clase:spike
  - oleada:legacy
  - sin-hito
dependencies: []
references:
  - crates/editor-wasm/src/lib.rs#submit_pending_change_set
type: spike
ordinal: 55000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
Las capabilities de un tercero no se basan exclusivamente en strings origin/actor cuando el caller no es confiable.

## Evidencia real requerida
Pruebas adversariales aisladas de principal spoofing, solicitudes no autorizadas al proxy y abuso de coste; no conectar APIs externas reales.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-wasm/src/lib.rs#submit_pending_change_set

Clave de migración: A08 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Documentar actor y límites de confianza efectivos (page/extension/local-proxy) mediante amenazas concretas sin inventar exposición remota. *(Verificado: docs/spikes/task55-identity-proxy.md con modelo por superficie; page ya es TCB, sin runtime de plugins de terceros en produccion, proxy solo loopback.)*
- [x] #2 Probar suplantación de un origin Human frente a plugin de terceros; definir si se requiere capability token emitido por el host o aislamiento. *(Verificado: sonda Principal 9/9 — cruce de tipos y lookalikes rechazados; suplantacion mismo-tipo obtiene Ok por diseno (TASK-22) pero exige script en el origen. Decision: KEEP_AS_IS hoy; token DEFER gateado a aislamiento de realm, un token en window no separa callers in-realm.)*
- [x] #3 Comprobar proxy 127.0.0.1: auth de llamadas locales; origin/content type; cuota y tamaño de request; ADOPT/ADAPT/KEEP_AS_IS según evidencia. *(Verificado ADAPT acotado: sonda real 9/9 — sin auth responde 400 de validacion (nunca 401/403), Origin ajeno no rechazado server-side, 415 text/plain, 413 body 3MiB, 30 llamadas sin 429. Slice minimo recomendado server-side: allowlist Origin/Host 403, quitar fallback Any fail-open, DefaultBodyLimit, tests oneshot. Mock Playwright KEEP_AS_IS.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-55)**: ADAPT acotado. Principal KEEP_AS_IS (suplantacion exige script en origen = TCB; token DEFER hasta aislamiento de realm). Proxy ADAPT con slice minimo server-side propuesto sin implementar (no se demostro agujero trivial en alcance local; vectores exigen proceso local o script en origen).
- **Evidencia**: docs/spikes/task55-identity-proxy.md (349 lineas); principal_parse 8/8, transaction_principal_permission 5/5, ai-proxy verde; sondas reproducibles /tmp/task55-poc (Principal 9/9, proxy 9/9, mock 3/3). NOT_RUN: proveedor real (por diseno), drive-by en navegador real (inferido), disparo live del fallback Any.
- **Residuales**: slice proxy (allowlist Origin/Host, DefaultBodyLimit, cuota, token opcional) como tarea futura si se adopta; higiene del mock (bind :: -> loopback) en tests.
- **Merge**: PR #246 squash `f024583` en `origin/main`; CI 12/12 pass en rerun (flake F7 de TASK-42 en el primer intento, ajeno al cambio documental).
