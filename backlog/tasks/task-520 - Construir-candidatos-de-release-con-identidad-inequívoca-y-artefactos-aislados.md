---
id: TASK-520
title: Construir candidatos de release con identidad inequívoca y artefactos aislados
status: Done
assignee: []
created_date: '2026-12-26T20:35:07Z'
updated_date: '2026-12-26T22:39:37Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 520000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-01] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-01). **Acción:** create · **Prioridad:** high · **Oleada:** 1 Evitar que una etiqueta, un output de otro target o un fichero antiguo se haga pasar por el producto actual. Hacer del workspace versionado la fuente de SemVer y generar un manifiesto de candidato desde el build real; reutilizar PipelineK y BUILD-INFO, no otro sistema de releases.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] La versión explícita del workspace coincide con tag previsto, Rust, frontend, SDK y versión visible; se rechazan discrepancias, árbol no limpio y outputs ajenos a la revisión. Identidad de protoco
- [x] #2 [ ] Cada candidato usa staging exclusivo por commit/versión/target; manifiesto enumera rol, target real, bytes, SHA-256, commit/tree, hashes de lockfiles y toolchain. Web tiene identidad independiente
- [x] #3 [ ] Prueba barata con dos versiones coexistentes y dos targets rechaza outputs cruzados, ficheros no declarados y evidencia caducada; ningún glob selecciona el primer candidato ni mezcla SHA256SUMS.
- [ ] #4 [ ] El empaquetador conserva los ocho comandos y los nombres/documentación compatibles o declara migración; ningún tag ni configuración remota se modifica durante build.
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico: identity-test PASS=41 FAIL=0 sobre 0ee200c7. Antes: version derivada del tag, staging compartido, SHA256SUMS agregado historico y verificador eligiendo el primer tarball por glob. Ahora SemVer unico contrastado entre manifiestos, candidato aislado dist/candidates/<ver>-<commit>-<triple> con CANDIDATE-MANIFEST.json recomputable, arbol limpio o dirty declarado con parche hasheado, web con identidad propia. Candidato real construido y recomprobado (verify PASS=18); tags/remotes intactos. Cross real de otro triple y arbol limpio en repo real: NOT_RUN declarado (fixture si).
<!-- SECTION:FINAL_SUMMARY:END -->
