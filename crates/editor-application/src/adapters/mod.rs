//! Application adapters — concrete implementations of ports.

#[cfg(not(target_arch = "wasm32"))]
pub mod filesystem;
pub mod in_memory;

#[cfg(not(target_arch = "wasm32"))]
pub use filesystem::{FilesystemProjectStore, SystemClock, content_revision};
pub use in_memory::InMemoryProjectStore;
