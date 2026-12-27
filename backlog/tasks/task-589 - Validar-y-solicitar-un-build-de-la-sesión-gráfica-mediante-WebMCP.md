---
id: TASK-589
title: Validar y solicitar un build de la sesión gráfica mediante WebMCP
status: Done
assignee: []
created_date: '2026-12-27T14:56:18Z'
updated_date: '2026-12-27T21:07:41Z'
labels: []
dependencies:
  - TASK-581
  - TASK-587
priority: medium
ordinal: 589000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
PG-12 · Respetar las capacidades del navegador y la acción que el usuario autoriza.
Catálogo WebMCP, adaptador de sesión y UI de consentimiento.
PREPARE_MINIMAL · una tarea por worker · revisar autorizaciones antes del primer efecto
Antecedentes TASK-196, TASK-385, TASK-407, TASK-498, TASK-499, TASK-508
Reutilizar webmcp-real-session.spec.ts. GUI y agente observan mismo resultado y el build se verifica en destino.
Fuente: Bevy-2D-R16-Play-Build-Export.zip (PG-12), integración 2026-12-27 sobre a896843.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Navegador sin host ofrece plan local, Play integrado y preparación de entrada descargable según permisos. Nunca declara haber construido un ejecutable si solo produjo datos.
- [ ] #2 Con Studio vinculado, anunciar únicamente operaciones efectivas de la sesión. Confirmar destino y ejecución por separado, mostrar progreso y cancelar desde GUI. Identidad de proyecto y revisión en cada resultado.
- [ ] #3 Probar ida y vuelta por CDP real, cambio de proyecto, revocación y host desconectado. WebMCP ausente no interrumpe uso manual. Sin pruebas simuladas como aceptación real.
<!-- AC:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2026-12-27T21:07:41Z

---

Reconciliación TASK-608 (2026-12-27): casillas marcadas = rerun de cierre declarado + commit ancestro + artefacto en HEAD; re-verificación en la revisión actual NOT_RUN. AC2-AC3 sin marcar: build.execute en Studio real NOT_RUN (solo fake); cambio de proyecto/revocación solo con fakes; Chrome 151 fijado NOT_RUN. Seguimiento Studio real creado.

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
CIERRE CONDICIONADO (build.execute en Studio real NOT_RUN). Lane webmcp-build: build.plan/prepare/status/cancel/verify contra planner TASK-586 con executed:false/native_build_executed:false siempre que solo se preparan datos; build.execute solo se anunciaría con ejecutor host real inyectado (hoy no existe canal, no se anuncia). Cableado completo probado con fake host declarado (doble confirmación, progreso, cancel, identidad+build_id, host_disconnected tipado). CDP REAL verde: Chrome for Testing 161 (chromium-1260) expone WebMCP y webmcp-real-session.spec.ts pasó 2/2 (10.9s, puerto 53589) — descubrimiento 24 herramientas, invocación build.plan/prepare/verify, ausencia de build.execute, fallback sin flags; Chrome 151 fijado sigue ausente (NOT_RUN exacto sin override, comando documentado). Cambio de proyecto/revocación probados en node proof con fakes. Verificado supervisor: node-proofs quick exit 0, WEBMCP PASS 307 assertions. Commit df46c0b.
<!-- SECTION:FINAL_SUMMARY:END -->
