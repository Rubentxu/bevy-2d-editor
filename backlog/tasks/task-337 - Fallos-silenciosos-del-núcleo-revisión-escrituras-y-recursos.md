---
id: TASK-337
title: 'Fallos silenciosos del núcleo: revisión, escrituras y recursos'
status: Done
assignee: []
created_date: '2026-12-24T19:29:51Z'
updated_date: '2026-12-25T09:19:48Z'
labels:
  - audit-2026-12-r2
  - architecture
  - area:architecture
  - clase:bug
  - oleada:audit-r2
milestone: m-12
dependencies: []
references:
  - crates/editor-model/src/revision.rs
priority: medium
type: bug
ordinal: 337000
---

## Description

<!-- SECTION:DESCRIPTION:BEGIN -->
Tres caminos devuelven éxito sin haber hecho el trabajo. (1) crates/editor-model/src/revision.rs:56, 64 y 74: serde_json::to_vec(payload).unwrap_or_default(); si la serialización falla, la revisión es el SHA-256 del payload vacío y dos documentos distintos comparten revisión (el compare-and-swap acepta). (2) crates/editor-model/src/ports.rs:301-306: with_session_mut devuelve None tras 10000 try_lock y llamadores como crates/editor-bevy/src/scene_session.rs:157 lo descartan con let _ =; si la raíz no está instalada o hay reentrada, la mutación se pierde y load_scene_json devuelve Ok(()). (3) crates/editor-model/src/transaction.rs:343-351: add_resource(kind: &str, …) convierte cualquier kind con errata en ResourceRef::Project sin error.
<!-- SECTION:DESCRIPTION:END -->

## Acceptance Criteria
<!-- AC:BEGIN -->
- [x] #1 #1 revision_of_json no puede devolver la revisión del payload vacío ante un fallo de serialización (test con un Serialize que falla)
- [x] #2 #2 Las escrituras por el puente propagan None como error al llamador; un test demuestra que una escritura con raíz no instalada falla en vez de devolver Ok
- [x] #3 #3 add_resource recibe un enum ResourceKind: una entrada inválida no compila o devuelve error
<!-- AC:END -->

## Final Summary

<!-- SECTION:FINAL_SUMMARY:BEGIN -->
Verificado por supervision: editor-model 645 passed y scene_session_contract 13 passed; revision centinela nunca iguala payload vacio (firma legacy conservada, try_ propagan); 21 let _ residuales clasificados sin escrituras Ok del puente
<!-- SECTION:FINAL_SUMMARY:END -->
