//! Target-independent f32 trigonometry for the rig domain (TASK-794).
//!
//! `std`'s `sin`/`cos`/`atan2` delegate to the platform libm: wasm32
//! and native builds can differ in the last ULP, which made a baked
//! rig walk clip hash to a different `rig_revision` in the browser
//! (WASM) than in the CLI/MCP native surfaces — breaking the CAS
//! token interop the shared rig contract promises ("Equal states
//! always yield equal revisions, on every surface"). Routing the
//! rig FK/IK/motion math through the pure-Rust `libm` crate gives one
//! bit-exact result on every target.

/// Deterministic `sin` (f32) via the pure-Rust `libm` crate.
pub(crate) fn sin(x: f32) -> f32 {
    libm::sinf(x)
}

/// Deterministic `cos` (f32) via the pure-Rust `libm` crate.
pub(crate) fn cos(x: f32) -> f32 {
    libm::cosf(x)
}

/// Deterministic `(sin, cos)` (f32) via the pure-Rust `libm` crate.
pub(crate) fn sin_cos(x: f32) -> (f32, f32) {
    (libm::sinf(x), libm::cosf(x))
}

/// Deterministic `atan2(y, x)` (f32) via the pure-Rust `libm` crate.
pub(crate) fn atan2(y: f32, x: f32) -> f32 {
    libm::atan2f(y, x)
}
