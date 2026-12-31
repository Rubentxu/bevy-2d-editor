---
id: TASK-811
title: Studio B01 | Integrar el parche nativo sin perder las operaciones de main
status: To Do
assignee: []
created_date: '2026-12-31T17:17:43Z'
updated_date: '2026-12-31T22:54:42Z'
labels:
  - studio-b01
  - studio-nativo
dependencies: []
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - crates/editor-bevy/src/bin/play-window/studio.rs
  - crates/editor-application/src/scene_cli/atlas_sprite.rs
  - docs/roadmaps/MASTER_ROADMAP.md
  - docs/studio-consolidacion/paridad/B01.md
priority: high
ordinal: 811000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en integración Rust. Reconciliar en rama aislada 0038a7e desde 89acb0a con 54024fa4d16fd214a09ae8c0200d7bc8df716da9 y revisar cualquier avance posterior. Tratar el cambio de prioridad en el plan maestro solo tras adopción. Mantener web y formatos.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y comparativa de ramas, arranque y resultados Rust. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Se identifican ambos árboles, conflictos y resolución. El binario abre una copia de Islas, mueve una entidad, deshace, guarda y vuelve a abrir.
- [ ] #2 En la misma revisión sprite.compose_export devuelve el segundo cuadro correcto y atlas.pack conserva dos piezas. El catálogo y sus pruebas siguen reconociendo ambas operaciones.
- [ ] #3 Control negativo. Retirar una operación en copia de prueba hace fallar la comprobación aunque Studio arranque. Una base distinta obliga a recalcular el delta.
- [ ] #4 Reconciliar también 8af863e7 y cualquier avance posterior. Verificar los casos de sprite y mapas de iluminación de TASK-798 y TASK-801 antes y después de incorporar el parche. Mantener el parche fuera del importador.
- [ ] #5 Verificar en la revisión candidata las filas activas de B01 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar comparativa de ramas, arranque y resultados Rust y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Implementation Notes

<!-- SECTION:NOTES:BEGIN -->
### INT-B01 · Verificación parcial de la integración nativa

Sesión codex-studio-16, reserva studio16-811, generación 1. El candidato GitHub 5106d91bb8d1f838c33717b0483a7c64cbe6a78c comparte el árbol 826fe7416994942157e897f022f3af8af5c6c37f con la revisión local ensayada c76791adff0e81bfd90711f700c4bdd6c3f2a3f7. La base de producto es 6e303c4a9f0c0148fec61e4075b204e3e4a96883, árbol 18cd6f6bf803371744c92edd6afccc20f33f30ff.

- **PASS · Reconciliación.** Se revisó el parche 0038a7e0 desde 89acb0a, incluidos los avances de main por 54024fa, 8af863e7 y 8d0fd3eb. Tras TASK-805 se recalculó el delta sobre 6e303c4. `git apply --check --cached` pasó en índice aislado y la aplicación directa produjo el árbol 769571e17cb91aeef16322299cc07682babac9a3. El candidato añade al parche ajustes de formato, agrupación de parámetros Bevy y un control de recurso ausente. Los 16 archivos del delta no coinciden con los 14 de TASK-805. Sin conflictos ni cambios del importador o del plan maestro.
- **PASS · GUI independiente.** Linux, Xvfb 1440×900, Vulkan por software, ventana 960×640, binario SHA-256 a13837499e0da739bf70481f7a7b833b5253bb8b0be14cabd4ded588e666e9f2. Con `play-window --editor --project <copia>` se abrió el muelle de Islas de Bronce. Mayús+Derecha desplazó player de (−270, −116) a (−260, −116). Ctrl+Z restituyó la imagen y el archivo quedó intacto. Tras avanzar 16 unidades y guardar con Ctrl+S, la comparación de todo el JSON mostró únicamente X = −254. En otro proceso, Derecha y Ctrl+Z dieron −253 y −254. El recorte 960×500 en (0, 70) cambió 3511 píxeles al mover y 0 al deshacer frente al inicio. Hubo 0 diferencias entre guardado y reapertura.
- **Limitación de entrada.** En el primer intento sobre este árbol a 1,7–2,5 FPS solo se registraron cinco de seis pulsaciones simples, y el archivo coincidía con el registro en X = −255. La repetición sobre copia limpia, con pulsaciones simples de 600 ms y pausas de 1,8 s, alcanzó −254. La fiabilidad con entrada rápida a baja tasa de fotogramas sigue pendiente de caracterización.
- **PASS · Otro proyecto y recurso ausente.** Se abrió el nivel 1 de lumi-gravedad, El despertar (gravedad). Al retirar lumi.png en otra copia aparecieron el sustituto magenta y un diagnóstico en stderr que identifica player y resources/lumi.png.
- **Reversión.** Se conservaron los originales y se trabajó en copias desechables. Para retirar el cambio de producto antes de integrar, descartar la rama candidata. Si se integra, revertir el commit de integración efectivo en una rama de trabajo y repetir los controles afectados. No restaurar Cargo.lock por separado.

- **PASS · Operaciones y regresiones Rust.** El equipo de implementación registró 76 pruebas superadas antes y 76 después de incorporar el parche, incluidos los casos de sprite y mapas de iluminación de TASK-798 y TASK-801. Se comprobó el segundo cuadro de `sprite.compose_export` y la conservación de dos piezas por `atlas.pack`.
- **PASS · Control negativo del catálogo.** Al retirar `sprite.compose_export` en una copia, `inventory_matches_committed_json` falló como se esperaba con salida 101. Tras restaurarla, 1/1 pasó. Evidencia local del equipo en `work811/control805.log`, `work811/removed.log` y `work811/candidate805.log`. Las capturas, el registro y las comparaciones de la verificación independiente se conservaron localmente en `qa811/proof/`.

- **PASS · Consumidores en el candidato.** Se superaron 232/232 pruebas seleccionadas, repartidas en las 76 comunes ya indicadas, 55 de play-window, 94 de preview_runtime, 4 de loader y 3 de play_window_headless. El control negativo y su recuperación se contabilizan aparte. Sin nuevos cambios señalados por rustfmt. Inventarios correctos. PipelineK 0.103.0 superó `validate`.
- **FAIL · T4.** La ejecución b9278dc8-eab4-4a7f-a98b-25a7bfcb537a terminó en FAILURE en dependency-audit, `full.pipeline.kts:44`. El comando `bld rust cargo audit` devolvió 127 porque falta bld. El host también carece de cargo-audit.
- **NOT_RUN · Pendiente de integración.** La auditoría de dependencias no llegó a ejecutarse. Playwright descubrió las pruebas de 16/16 configuraciones y no se acredita su ejecución. Reanudar en un host con bld y cargo-audit, reconfirmar la punta de main y recalcular el delta si cambió, ejecutar T4 completo y comprobar los recibos quick y contracts para el destino exacto. TASK-811 permanece abierta y sin fusionar.
<!-- SECTION:NOTES:END -->

## Comments

<!-- COMMENTS:BEGIN -->
author: codex-studio-16
created: 2026-12-31T22:26:01Z

---

COORDINATION_EVENT_V1 {"actor":"codex-studio-16","at":"2026-12-31T22:13:04Z","claimId":"studio16-811","contractDigest":"sha256:02180ae18ca9244945ba80e2d8c966dd0f4742069fc462b1c2a1bcc328790d93","generation":1,"harness":"codex","id":"evt-eae2e31864544b678c75f9e47291c840","leaseUntil":"2027-01-01T00:03:04Z","originalStatus":"To Do","resources":["repo://Rubentxu/bevy-2d-editor/*"],"type":"CLAIM","v":1,"workingStatus":"In Progress"}

---

author: codex-studio-16
created: 2026-12-31T22:54:32Z

---

COORDINATION_EVENT_V1 {"actor":"codex-studio-16","at":"2026-12-31T22:54:26Z","claimId":"studio16-811","evidenceRef":"https://github.com/Rubentxu/bevy-2d-editor/commit/5106d91bb8d1f838c33717b0483a7c64cbe6a78c","generation":1,"id":"evt-ae1308c769994d63b0f92d2b947720b2","type":"CHECKPOINT_READY","v":1}

---

author: codex-studio-16
created: 2026-12-31T22:54:41Z

---

COORDINATION_EVENT_V1 {"actor":"codex-studio-16","at":"2026-12-31T22:54:34Z","claimId":"studio16-811","evidenceRef":"https://github.com/Rubentxu/bevy-2d-editor/commit/5106d91bb8d1f838c33717b0483a7c64cbe6a78c","generation":1,"id":"evt-fa7c431b8b35496193eb81a84b8c5289","resourcesClear":true,"type":"RELEASE","v":1}

---
<!-- COMMENTS:END -->
