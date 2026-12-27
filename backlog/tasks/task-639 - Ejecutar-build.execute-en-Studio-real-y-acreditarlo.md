---
id: TASK-639
title: Ejecutar build.execute en Studio real y acreditarlo
status: Done
assignee: []
created_date: '2026-12-27T21:09:18Z'
updated_date: '2026-12-27T22:00:12Z'
labels: []
dependencies: []
priority: high
ordinal: 639000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Sucesora de TASK-581 y TASK-589 AC2-AC3 (reconciliación TASK-608). Hoy build.execute solo está cableado con fakes; no hay canal host real desde GUI/WebMCP. Acreditar con el proveedor Studio real: ejecución, cambio de proyecto y revocación.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 build.execute se ejecuta contra Studio real y el resultado (éxito o error tipado) queda registrado con revisión exacta.
- [ ] #2 Cambio de proyecto y revocación probados en el canal real, no solo con fakes.
- [ ] #3 Si el canal host no existe aún, la tarea entrega el diseño mínimo del canal o declara el bloqueo con evidencia, sin marcar PASS.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Canal host real implementado y probado ejecutor↔host: sidecar HTTP std-only opcional en editor-mcp-server (--http-port/--http-out-dir tras --allow-game-build, loopback con guarda Host + token efímero, revoke real) y ejecutor fetch tipado en el navegador sobre el seam existente, sin servidor paralelo. Evidencia real: build HTTP 200 phase=built con BUILD-INFO en disco (plantilla real, proyecto copiado a tmp); revisión incorrecta → revision_conflict tipado; sin token 401; Host extranjero 403; revocación en ambos extremos. Verificado supervisor: tests http_build 4/4. Commit 6aff0e0. CONDICIÓN (no PASS de sesión): build.execute a nivel sesión WebMCP llega al host pero falla tipado porque la huella TS y la Rust difieren para los mismos ficheros — sucesora TASK-641. Fuera de reserva: inyectar el ejecutor en App.tsx y registrar el proof en node-proofs (incluidos en TASK-641). Límites documentados: progreso grueso por POST síncrono y cancel no para el build en el host.
<!-- SECTION:FINAL_SUMMARY:END -->
