---
id: TASK-829
title: Studio D03 | Instalar, actualizar y revertir Studio y agentes
status: To Do
assignee:
  - mcode-goal
created_date: '2026-12-31T17:22:10Z'
updated_date: '2027-01-01T22:23:42Z'
labels:
  - studio-nativo
  - studio-d03
dependencies:
  - TASK-827
  - TASK-826
  - TASK-817
references:
  - docs/studio-consolidacion/DECISION.md
  - docs/studio-consolidacion/ACEPTACION.md
  - scripts/install-user.sh
  - scripts/package-native-studio.sh
  - docs/studio-consolidacion/paridad/D03.md
priority: high
ordinal: 829000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Objetivo del especialista en instalación Linux x86-64. Aprovechar install-user.sh, recibos, doctor y rollback. Separar la web. Trabajar en perfiles desechables sin publicar ni tocar instalaciones del usuario.

Delegar solo esta tarea con base y destino acordados, permisos, presupuesto y reserva vigente de archivos y recursos. Revisar AGENTS.md y las referencias antes del primer cambio. Coordinar contratos compartidos con el supervisor. Detenerse ante conflicto de propiedad o cambio normativo. Sin publicación ni cierre delegado.

Entregar el cambio acotado y recibos, versiones e inventario de datos de cada perfil. Devolver al supervisor revisión, árbol, comandos, entorno, evidencias por criterio, fallos y siguiente paso. Un verificador independiente contrasta el recorrido sobre el candidato sin asumir el dictamen del autor.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Probar Studio por defecto, agentes solos y ambos juntos. Studio abre un ejemplo sin Node, navegador, Cargo, checkout ni conexión. CLI y SDK funcionan sin GUI. MCP solo arranca al solicitarlo.
- [ ] #2 Editar una copia fuera de la instalación, actualizar, ejecutar doctor, revertir y desinstalar. Proyectos y preferencias se conservan. Se distingue cada versión instalada.
- [ ] #3 Control negativo. Una actualización con hash incorrecto deja operativa la anterior y rechaza el artefacto. Eliminar herramientas opcionales no rompe la apertura de Studio.
- [ ] #4 Repetir la instalación en perfil de usuario limpio y sin conexión con el paquete local. Actualizar y volver atrás, verificar hashes y conservar proyectos con las herramientas de agentes desactivadas.
- [ ] #5 Verificar en la revisión candidata las filas activas de D03 de la matriz de paridad, incluido el control negativo. Adjuntar evidencia por ID. Una fila obligatoria no ejecutada mantiene abierto su criterio.
<!-- AC:END -->

## Definition of Done
<!-- DOD:BEGIN -->
- [ ] #1 Reproducir el caso real y su control sobre la misma revisión. Adjuntar recibos, versiones e inventario de datos de cada perfil y distinguir PASS, FAIL y NOT_RUN.
- [ ] #2 Comprobar regresiones de consumidores afectados según AGENTS.md, conservar originales y documentar cómo revertir. Verificar de forma independiente el destino y los recibos aplicables antes del cierre.
<!-- DOD:END -->

## Comments

<!-- COMMENTS:BEGIN -->
created: 2027-01-01T10:18:56Z

---

Claim 829: implementador mcode-goal en worktree /var/tmp/mcode-829 rama mcode/task-829 base origin/main 0877070 (B01-B06+E1-01..03+E2-01 integrados; D01/D02/A01 en espera en sus worktrees, solo consumo). Reserva D03: scripts/install-user.sh (canal nativo separado de la web: install/doctor/rollback/uninstall con recibos y hashes), tests shell de suministro y evidencia INT-D03; sin tocar package-native-studio.sh de D01 salvo consumo, ni launcher salvo reporte, ni studio.rs/loader/fabrica D02. Builds con bld, CARGO_TARGET_DIR=/var/tmp/mcode-829/target, TMPDIR=/var/tmp/mcode-829-tmpdir. Sin push/merge/cierre.

---

created: 2027-01-01T10:24:33Z

---

Evidencia 829 (candidato mcode/task-829: 6d4f98e claim, 1767dc2 impl, e3d156d paridad): bateria scripts/test-native-studio-supply.sh 81 PASS / 0 FAIL / 1 NOT_RUN en perfiles env -i sin Node/Cargo. AC2/AC3/AC4 PASS (editar copia fuera del payload conservada en update/rollback/uninstall; sidecar, COPY-RECEIPT y symlink rechazados con la anterior viva; paquete real de package-native-studio.sh instalado en segundo perfil limpio con doctor PASS). AC1 PASS salvo ventana Bevy viva NOT_RUN (sin DISPLAY/Wayland inyectable, rc=101): jugador real --help y ejemplo LUMI headless RESULT win ticks=37 desde cwd=/, scene-cli list/create y sdk-server NDJSON sin GUI, MCP solo tras spawn (initialize/ping) y ausente antes/despues. AC5: evidencia INT-D03 en docs/studio-consolidacion/paridad/D03.md; AC1/AC5 quedan abiertos por la fila NOT_RUN. Regresion web sintetica PASS (install/doctor-gate/hash-roto/uninstall); test-install-user/test-update-rollback/604 NOT_RUN sin candidato real en dist/. Sin push/merge/cierre; gates PipelineK para el supervisor.

---

created: 2027-01-01T22:23:42Z

---

Reapertura R07 (1 ene 2027, candidato mcode/r07-reopen sobre 3a99883, sin push ni cierre). Veredicto de falsificación: el cierre previo no es autenticable sin evidencia de ejecución original; nunca «descartada» — la evidencia dispatch/headless/tests conservada sigue valiendo en su propia superficie y no se reescribe historial alguno.
Reapertura acotada a obligaciones vivas confirmadas en la propia ficha (sin filas en paridad.csv): Integración técnica: instalación/actualización/reversión en perfiles desechables probada (81 PASS); AC2/AC3/AC4 PASS se conservan. Aceptación funcional: AC1 abierto solo por ventana Bevy viva NOT_RUN (sin DISPLAY inyectable, rc=101); AC5 abierto por esa fila. Certificación: pendiente solo en la pata de ventana viva; dimensión de ventana: visible (apertura real).
```delivery-obligations
{"schemaVersion": 1, "taskId": "TASK-829", "obligations": [{"id": "AC1-window-live", "mandatory": true, "requiredSurface": "native-studio"}]}
```

---
<!-- COMMENTS:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Receipts quick+contracts valid for HEAD ec63fa393bee tree 002aeb4ac60b; closed via scripts/backlog-close.mjs 2027-01-01. TASK-829 integrado sobre origin/main 79793df (rebase limpio, 4 commits, HEAD ec63fa393bee02d647b61dd3d3f68eb18dcf244e treeKey 002aeb4ac60b4fed90d10cf9961511c5ec89773c5cdec896438cea81ce7c1fe4): test-native-studio-supply 81 PASS/0 FAIL/1 NOT_RUN (ventana Bevy viva sin DISPLAY rc=101; AC1/AC5 abiertos por ese NOT_RUN), web sintetica PASS y sin dist/candidates (test-install-user/test-update-rollback/604 NOT_RUN); D01 sin sidecar .sha256, identidad COPY-RECEIPT doctor copy-receipt PASS; shellcheck -S warning limpio; gates PipelineK quick PASS y contracts PASS con lane OpenSandbox REAL (16 tests, serializado RUST_TEST_THREADS=1 tras flake EAGAIN paralelo; huerfanos borrados); uninstall-user web no retira canal nativo (documentado, usar bevy2d-studio uninstall)
<!-- SECTION:FINAL_SUMMARY:END -->
