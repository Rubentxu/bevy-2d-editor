---
id: TASK-831
title: Studio D04 | Repetir el recorrido de autoría y juego en un equipo limpio
status: To Do
assignee:
  - mcode-goal
created_date: '2026-12-31T17:22:37Z'
updated_date: '2027-01-01T22:23:44Z'
labels:
  - studio-nativo
  - studio-d04
dependencies:
  - TASK-829
  - TASK-828
  - TASK-830
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - docs/distribution-plan.md
  - docs/studio-consolidacion/ROADMAP.md
  - docs/studio-consolidacion/paridad/D04.md
priority: high
ordinal: 831000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en validación independiente. Ejecutar sobre un solo candidato Linux optimizado sin cambiar código. Aplicar los recorridos E1–E4 completos y registrar los fallos en su tarea de origen. Sin certificación o publicación automática.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y informe por recorrido y destino con huellas de artefactos. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 En equipo limpio crear sala, soltar PNG, colocar suelo y colisión, guardar, reabrir, jugar, detener y exportar sin terminal. Medir tiempo, pasos externos y ayuda. Abrir la copia editable en otro equipo.
- [ ] #2 Repetir E1–E4 con Islas y LUMI antes y después de reabrir. Comparar IDs, estado e imagen a pasos iguales en Play, arnés y juego cuando proceda. Contrastar fotogramas, evento y anclaje en el ejecutable real.
- [ ] #3 Separar arranque y calentamiento. En la misma GPU física, controlador, resolución y entradas, medir tres pasadas de 60 s por modo con paneles visibles, ocultos y juego solo. Informar mediana, p95, p99, tardíos, CPU, GPU y memoria.
- [ ] #4 Control negativo. Desconectar el clip, omitir rig o ignorar grafo en copias de control debe impedir un veredicto global positivo. Una ruta no ejecutada no se declara verificada.
- [ ] #5 Exigir resultados por criterio de interfaz, efecto, destino y revisión sin promediar fallos. Reproducir la primera divergencia con misma cámara y entrada. Un test de HTML no certifica el producto nativo.
- [ ] #6 Verificar en la revisión candidata las filas activas de D04 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar informe por recorrido y destino con huellas de artefactos y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T19:09:50Z

---

Claim mcode/task-831 base d7dea85: recorrido D04 en equipo limpio (perfiles desechables, canal nativo D03, empaquetado D01, export F9/gate D02, jugador separado). Solo consumo; huecos de produccion se documentan sin parchear.

---

created: 2027-01-01T19:24:51Z

---

Evidencia D04 por AC (candidato mcode/task-831, base origin/main d7dea85; claim 9ce6437, arnes d3f5614, paridad 6193b84): scripts/test-clean-room-journey-d04.sh corrida limpia final 74 PASS/0 FAIL/9 NOT_RUN, GLOBAL NOT_VERIFIED. AC1 38/0/2 PASS dispatch+headless (sala con espacios/acentos: create, asset-import PNG, suelo+game.PlatformCollider, guardar/reabrir, headless RESULT ticks=4, detener/exportar sin tocar documento, build+export+verify, otro equipo D01 package -> D03 install env-i doctor PASS, edicion+restauracion; 31 pasos externos + 3 ayuda; crear-colocar-mover 296ms; total 72,8s); ventana viva/F9 vivo NOT_RUN. AC2 27/0/2 PASS dispatch/headless (E1 x42, E2 sprite FlipH+atlas 2 frames, E3 paso@250, E4 chest key0 0.23, antes/despues de reabrir en B byte-identico, jugador separado trace identico first-diff none, LUMI win ticks=37 identico A/B con mismos IDs); imagen/evento/anclaje visual NOT_RUN. AC3 1/0/3 NOT_RUN obligatorio (solo headless: arranque mediana 26ms, headless 82ms, RSS ~117MB; 3x60s ventana paneles/GPU NOT_RUN). AC4 8/0/1 PASS puerta+veredicto (missing PNG, invalid_clip Correr y corrupt integrity_mismatch bloquean sin carpeta ni danar guardado; verdict(fail/notrun)=NOT_VERIFIED autocomprobado); rig/grafo en ventana NOT_RUN. AC5 PASS informe (resumen por criterio sin promediar + localizador primera divergencia; HTML nunca acreditado NOT_RUN; pixeles NOT_RUN). AC6 OPEN por su regla: INT-D04 documentado en docs/studio-consolidacion/paridad/D04.md con huellas (plan 056f0080..., escena A/B 6435b668..., BUILD-INFO 7e80cae6..., template debug 55ef6010...); obligatorias vivas NOT_RUN mantienen AC1/AC2/AC3/AC6 abiertos. HALLAZGO H1 menor (sin parchear, fuera de reserva): reescritura generica acorta repr f64 de 100/1534 floats f32-bit-identicos (max 5,7e-14); identidad semantica intacta, bytes/huella solo vuelven con restauracion de bytes (probada). Regresiones: a02 7/7, project_transfer_d01 4/4, game_build 37/37 (d02 6/6), play-window e10 20/20, test-package-native-studio 6/6, test-native-studio-supply 81 PASS/1 NOT_RUN. Sin push/merge/cierre; recibos PipelineK NOT_RUN (puerta integrador). Revert: git revert 6193b84 d3f5614 (claim aparte). Tmpdirs: /var/tmp/mcode-831 (worktree+target+alsa-shim), /var/tmp/mcode-831-tmpdir (TMPDIR+probe1+d04-run1/2.log+workdirs tmp.lFlhOb9MLy y tmp.xyZnBIYpuN conservados).

---

created: 2027-01-01T22:23:44Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Reapertura transversal D04: Integración técnica: recorrido dispatch/headless en equipo limpio probado (GLOBAL NOT_VERIFIED histórico, 74 PASS/0 FAIL/9 NOT_RUN); eso no certifica ventana. Aceptación funcional: sin filas propias en paridad.csv; AC3 (ventana/GPU 3×60 s) y AC6 abiertos por su regla en la ficha. Certificación: pendiente del viaje completo en ventana real de la versión entregada, con igualdad inspector=dibujo verificada y sin resurrección de borradores descartados/deshechos (incidencias 2 y 3 del LEEME R07; controles headless r07_* rojos en B4). Dimensiones de ventana: visible, teclado, estado, efecto, persistencia, por recorrido y destino, sin promediar fallos.
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-831", "obligations": [{"id": "D04-full-journey-window", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "inspector-equals-drawing", "mandatory": true, "requiredSurface": "native-studio"}, {"id": "no-draft-resurrection", "mandatory": true}, {"id": "AC3-perf-window", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD 2d9732aca274 tree d07f99f01425; closed via scripts/backlog-close.mjs 2027-01-01. D04 harness re-run 74 PASS/0 FAIL/9 NOT_RUN GLOBAL NOT_VERIFIED (9 live legs NOT_RUN by design; AC1/AC2/AC3/AC6 remain open, NOT_RUN never counted PASS); regressions A02 7/7, D01 4/4, game_build lib 37/37 (d02 6/6), play-window e10 20/20, shell package 6/6, supply 81 PASS/1 NOT_RUN; H1 declared unpatched: generic rewrite shortens f64 repr on 100/1534 floats, f32-bit-identical (max 5.684e-14), bytes return only on byte-restore; OpenSandbox lane REAL 16/16 PASS in contracts (no NOT_RUN entry); own shellcheck debt SC2086/SC2015 fixed in b78f6af/2d9732a.
<!-- SECTION:FINAL_SUMMARY:END -->
