---
id: TASK-641
title: Unificar la huella de build entre el builder TS y el plan Rust
status: To Do
assignee: []
created_date: '2026-12-27T22:00:01Z'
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
