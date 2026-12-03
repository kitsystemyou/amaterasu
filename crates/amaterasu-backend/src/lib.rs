//! Dual-backend abstraction for Amaterasu.
//!
//! - [`HeadlessBackend`]: Deterministic in-memory backend for CI and non-Windows UI testing.
//! - `Win32Backend` (available on `target_os = "windows"`): Direct Win32/DWM/Shell FFI backend.

pub mod backend;
pub mod headless;
#[cfg(target_os = "windows")]
pub mod win32;

pub use backend::{BackendError, PlatformBackend};
pub use headless::{HeadlessBackend, HeadlessNode};
#[cfg(target_os = "windows")]
pub use win32::Win32Backend;
