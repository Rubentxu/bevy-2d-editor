---
id: TASK-525
title: Promover un candidato certificado a release verificable sin reconstruirlo
status: Done
assignee: []
created_date: '2026-12-26T20:35:50Z'
updated_date: '2026-12-27T07:54:33Z'
labels:
  - r14
  - distribucion
dependencies: []
priority: high
ordinal: 525000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
[DIST-06] Propuesta R14 distribución (paquete Bevy-2D-R14-distribucion-backlog.zip, /tmp/r14/propuestas.md#DIST-06). **Acción:** create · **Prioridad:** high · **Oleada:** 1 Completar flujo actual de PipelineK y publicación autorizada de GitHub Releases; reusar script CycloneDX. No convertir publicación en job automático privilegiado.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 [ ] Una release candidate fija revisión limpia y lista exacta de assets aprobados, incluyendo SBOM con alcance declarado y locks/manifest/digests; generar con resolución bloqueada o fallo, nunca commi
- [x] #2 [ ] Stable apunta solo a candidato certificado; beta/RC explícito y opt-in, mismo contenido si se promueve sin cambiar identidad. No mover/reutilizar tags ni renombrar versión SemVer de un RC como est
- [x] #3 [ ] Draft con assets exactos previo a publicación autorizada; habilitación de inmutabilidad/attestation si disponible y autorizada, firma verificable con identidad/política decidida; no llamar firma a
- [ ] #4 [ ] Descargar bytes públicos y confirmar identidad, digests y smoke mínimo; preservar la anterior release y documentar plataformas NOT_RUN y avisos de compatibilidad. Si falta autorización/firmante, c
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Supervision reverifico el cierre condicionado: commit b5d57cf con mecanismo de promocion completo y verificado localmente (promocion sobre copia con hashes, tamper rechazado, idempotencia; salidas en el informe del worker). No existia paso ejecutable candidato->release. El acto de publicar (tag remoto/registro) NO se ejecuto: requiere autorizacion del operador y queda nombrado como paso pendiente del supervisor, no declarado hecho.
<!-- SECTION:FINAL_SUMMARY:END -->
