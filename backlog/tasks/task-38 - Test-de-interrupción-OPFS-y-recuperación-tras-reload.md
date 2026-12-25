---
id: TASK-38
title: Test de interrupción OPFS y recuperación tras reload
status: Done
assignee: []
created_date: '2026-11-11T20:12:00Z'
updated_date: '2026-12-25T09:18:55Z'
labels:
  - area:rust
  - clase:task
  - oleada:roadmap-v1
milestone: m-8
dependencies:
  - TASK-5
references:
  - docs/roadmaps/v1.0-stabilization.md#B2D-H8.02
type: task
ordinal: 38000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
## Resultado observable
No se pierde el último estado confirmado ni se corrompe el proyecto en escrituras fallidas.

## Evidencia real requerida
Playwright con interrupción/reload en navegador real y fixture de assets, más prueba del adapter.

## Condiciones de implementación
Slice vertical pequeño. Caracterizar comportamiento antes de alterar internals. Preferir modificación mínima; ADOPT/ADAPT/KEEP_AS_IS/REVERT según evidencia. No crear documentos de tracking; registrar hallazgos, decisiones y PASS/FAIL/NOT_RUN en Backlog.md.

## Referencias de código o decisiones
- crates/editor-storage-web/src/lib.rs#OpfsProjectStore

Clave de migración: H8.02 (sin ID preasignado).
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 Inyectar fallo entre write temp/commit y validar recuperación sin estado híbrido. *(Verificado: 6 tests Rust de inyeccion de fallos en opfs_core.rs (shadow/commit/cleanup) + spec Playwright @full 4 casos con kill duro a mitad de guardado y reload real; durable = ultimo confirmado, sin .tmp restante, sin referencia hibrida.)*
- [x] #2 Project metadata y asset body mantienen orden/atomicidad declarados. *(Verificado: call-log del bridge aserta body shadow->commit->cleanup antes que metadata; interrumpir el body deja metadata describiendo v1. Falsacion: mutar a commit-antes-que-shadow -> 2 tests en rojo.)*
- [x] #3 Usuario recibe error accionable sin afirmar guardado exitoso. *(Verificado: defectos RED->GREEN corregidos — flush nativo no-op que devolvia Ok, flush que descartaba ops tras el primer Err (ahora requeue_front + AtomicRollback), hydrate que reescribia todo, y handleSaveAndSwitch sin try/catch (ahora toast Save failed + aborta el switch). Modal E2E: toast-error con causa, cero toast-success.)*
<!-- AC:END -->

## Notas de implementacion

- **Decision (2026-12-12, TASK-38)**: el protocolo real de produccion es atomic=false en todas partes (un createWritable+write+close por fichero; close = commit). La ruta atomica shadow existe sin llamante de produccion; no se cableo en esta tarea (fuera de whitelist) — la durabilidad descansa en close() + orden body-first declarado (TASK-4).
- **Defectos corregidos**: flush nativo no-op con Ok silencioso; drenado que perdia ops tras el primer error (reintento afirmaba exito sobre estado no durable); hydrate que reescribia cada fichero; handleSaveAndSwitch sin captura (switch procedia como si hubiera guardado).
- **Evidencia**: editor-storage-web 37 passed (31 + 6 nuevos, RED 6 failed antes); Playwright @full 4 passed x2; regresion crash-recovery 3 + cross-resource-atomicity 3; tsc/eslint/prettier/fmt limpios. NOT_RUN: ruta handleSaveAndSwitch E2E (patron de toast probado via modal); el spec @full no corre en jobs de PR (declarado) — los tests Rust de fallos si corren en CI.
- **Residuales**: protocolo shadow atomico sin cablear en produccion; mirror en sesion muestra bytes no confirmados hasta reintento/reload (preexistente); op permanentemente fallida bloquea posteriores hasta cesar el fallo (tradeoff deliberado).
- **Merge**: PR #227 squash `65c212e` en `origin/main`; CI 12/12 pass.
