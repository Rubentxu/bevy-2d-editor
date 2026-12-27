---
id: TASK-641
title: Unificar la huella de build entre el builder TS y el plan Rust
status: Done
assignee: []
created_date: '2026-12-27T22:00:01Z'
updated_date: '2026-12-27T22:07:42Z'
labels: []
dependencies: []
priority: high
ordinal: 641000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora del bloqueo de sesión de TASK-639 (reconciliación TASK-608). El canal host real llega al host, pero la huella TS (líneas path:sha256) no coincide con la Rust (JSON de inputs del grafo) para los mismos ficheros: TS 1e3a733a… vs Rust 8716dd9a… sobre platformer-minimal. Unificar en una única definición (la del contrato Rust, consumida por el builder TS) o demostrar equivalencia byte a byte del algoritmo. Incluye inyectar el ejecutor HTTP en App.tsx (buildHostExecutor) y registrar el test webmcp-host-build en el inventario de proofs.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Mismo proyecto y opciones: la huella del builder TS y la del plan Rust son idénticas, y build.execute de sesión WebMCP completa contra el host real (no solo ejecutor↔host).
- [ ] #2 Cambiar un fichero de entrada invalida ambas huellas por igual; el recibo del paquete sigue fuera de la identidad (TASK-618).
- [ ] #3 El ejecutor host queda inyectado en App.tsx tras el seam existente y el proof TS del ejecutor corre en el gate rápido.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Huella de build unificada con autoridad en el contrato Rust (SHA-256 del JSON canónico path→SHA-256 de inputs jugables de TASK-618, sin cambios Rust): el builder TS consume la misma definición en build-export-handoff.ts. Divergencia reproducida antes (Rust 8716dd9a… vs TS a7e99658…; el 1e3a733a… de TASK-639 no corresponde a ningún subconjunto de los 14 ficheros actuales con el algoritmo viejo). Después: TS == Rust sobre platformer-minimal, y el round-trip real sesión WebMCP→sidecar host completó con BUILD-INFO (plan_fingerprint 8716dd9a…, build_id b58162bf… de TASK-639); mutar una escena movió ambas huellas igual y el segundo execute completó. App.tsx inyecta el ejecutor host solo con ?studio-host= loopback válido. Verificado supervisor: node-proofs quick exit 0 (WEBMCP 366). Commit e70cf5a. Límites declarados: proyecto bloqueado con referencias rotas diverge hacia revision_conflict (fail-safe, Rust registra <absent>); sin verificación en navegador de la inyección en App (tsc/lint + sesión real fuera del navegador); 5 errores tsc preexistentes en webmcp-host-build.test.ts sin tocar (fuera de reserva). Con esto, TASK-639 queda desbloqueada a nivel sesión.
<!-- SECTION:FINAL_SUMMARY:END -->
