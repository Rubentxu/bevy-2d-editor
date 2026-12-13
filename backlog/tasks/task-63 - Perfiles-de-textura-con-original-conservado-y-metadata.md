---
id: TASK-63
title: Perfiles de textura con original conservado y metadata
status: In Progress
assignee: []
created_date: '2026-12-12T23:26:10Z'
updated_date: '2026-12-13T02:56:49Z'
labels: []
dependencies:
  - TASK-57
ordinal: 63000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Resultado: preparar pixel art e ilustracion mediante perfiles sobre el recurso original. La escena sigue referenciando el original; el perfil se relaciona por metadata (referencia a la fuente, huella de contenido, perfil y version, referencia al derivado si existe). Primer incremento: el perfil cambia parametros efectivos de muestreo sin transformar pixeles; los fingerprints identifican derivados obsoletos, no renombran recursos. Si la fuente cambia o falta el derivado, se sigue trabajando con el original. Depende de B20-02. Propuesta Bevy 0.20.1 (2026-12-12), paquete bevy-motor-propuesta-final. Clave de propuesta B20-08.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [ ] #1 Existen perfiles pixel-art e ilustracion como metadata del asset: fuente, fingerprint de contenido, perfil/version y referencia al derivado cuando exista.
- [ ] #2 Un perfil aplicado cambia los parametros efectivos de muestreo sin transformar los pixeles en este incremento, y la escena conserva la referencia al original.
- [ ] #3 Si la fuente cambia o el derivado falta, el sistema lo detecta y sigue trabajando con el original sin perdida.
- [ ] #4 Guardar y recargar conserva perfiles y metadata; no se atribuye al proyecto una identidad por contenido que hoy no tiene.
<!-- AC:END -->
