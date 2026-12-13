//! Bevy 0.20 anchor helper for the editor's preview world.
//!
//! Maps editor anchor strings (PascalCase: "Center", "TopLeft", ...) to Bevy 0.20's
//! `bevy::sprite::Anchor` Component value.
//!
//! This module is Bevy-dependent and NOT included in `scene-doc-verify` (the
//! bevy-independent test harness that bypasses `libudev-sys` on Fedora).

use bevy::math::Vec2;
use bevy::sprite::Anchor;

/// Map our `Anchor` enum string to Bevy 0.20's `bevy::sprite::Anchor` Component value.
///
/// `Anchor` is `pub struct Anchor(pub Vec2)` with 9 named constants (unchanged
/// in Bevy 0.20; the 0.20 sprite backend migration to `Mesh2d`/`SpriteMaterial`
/// did not change this component).
/// It is a separate Component auto-required by `Sprite` via `#[require(...)]`.
/// Returns `Anchor::default()` (= `Anchor::CENTER`) for unknown or empty strings.
pub fn anchor_str_to_bevy_anchor(s: &str) -> Anchor {
    let (x, y) = crate::dynamic_scene::anchor_str_to_normalized_offset(s);
    Anchor(Vec2::new(x, y))
}
