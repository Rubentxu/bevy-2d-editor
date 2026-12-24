//! `editor-scene-cli` — non-interactive native scene CLI (TASK-172).
//!
//! Creates, saves, reopens and queries editor scenes stored in a real
//! project directory through the shared native semantic service
//! ([`SceneService`], TASK-191) — the same service `editor-mcp-server`
//! consumes — over the filesystem [`ProjectStore`] adapter. Stored
//! bytes are the editor JSON format, identical to what the web store
//! (`editor-storage-web`) keeps, so native and web projects round-trip.
//! Only argument decoding, envelope keys and exit codes live here;
//! commands, revision resolution and error codes are the service's.
//!
//! Output contract (agent-first):
//! - Success: one JSON object on stdout, exit code 0. `capabilities`
//!   prints the TASK-171 inventory JSON verbatim.
//! - Failure: nothing on stdout; one JSON object on stderr shaped as
//!   `{"ok": false, "command": ..., "error": {"code": ..., "message": ...}}`
//!   (plus `expected_revision`/`actual_revision` on revision conflicts).
//!
//! Exit codes:
//! - `0` — success.
//! - `2` — command-line usage error (Clap).
//! - `3` — `not_found`: the scene does not exist in the project.
//! - `4` — conflict: `already_exists` (create over an existing scene)
//!   or `revision_conflict` (save whose `--expected-revision` does not
//!   match the stored content; the stored scene is left untouched).
//! - `5` — `invalid_input`: unreadable `--from` file, or a document
//!   that is not valid editor JSON. Nothing is written. Kit commands
//!   also exit `5` with codes `incompatible_kit` (unsupported manifest
//!   format/domain version or unsatisfied dependency; nothing is
//!   installed) and `permission_denied` (kit source outside the
//!   authorized `--project-dir`).
//! - `6` — `store_error`: the underlying project store failed.
//!
//! A scene's revision is the SHA-256 hex digest of its stored bytes
//! (see the shared [`SceneService`]). `open`/`get`/`create`/`save`
//! report it, and `save --expected-revision <rev>` refuses to
//! overwrite a scene whose revision has moved on — atomically across
//! processes, so exactly one of two writers holding the same
//! revision wins and the conflict path never loses data.
//!
//! TASK-193 logic/animation commands (`logic-*`, `anim-*`) extend
//! the same service: Logic Graph bodies under `logic_graphs/`,
//! entity `editor.LogicBinding` binds, scene animation clips and
//! Sprite2D clip assignment. Mutating logic commands return the
//! model-generated inverse command (`inverse`) for undo replay via
//! `logic-apply`; animation mutations return the previous value
//! they replaced. No transitions exist in the model (declared
//! exception: `actuator.set_animation` switches clips).
//!
//! TASK-192 authoring commands (`entity-*`, `component-*`,
//! `instance-*`, `asset-*`, `scene-rename`, `schemas-list`) are
//! single semantic operations executed by the service over the
//! stored document — the caller never sends the whole document.
//! Every mutating authoring command accepts `--expected-revision`;
//! without it the service guards the write with the revision it read
//! at operation start, so a concurrent change is a
//! `revision_conflict` (exit 4), never a silent overwrite. Error
//! codes/exit codes are the shared service mapping above.

#[cfg(not(target_arch = "wasm32"))]
mod imp {
    use editor_application::scene_cli::execute;
    use editor_bevy::operation_log::ProcessorApply;

    pub fn main() {
        let args: Vec<String> = std::env::args().skip(1).collect();
        let result = execute(args, ProcessorApply);
        print!("{}", result.stdout);
        eprint!("{}", result.stderr);
        std::process::exit(result.exit_code);
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn main() {
    imp::main();
}

#[cfg(target_arch = "wasm32")]
fn main() {}
