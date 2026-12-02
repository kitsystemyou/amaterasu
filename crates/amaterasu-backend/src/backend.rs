use std::fmt;

use amaterasu_core::{DpiScale, Size, SystemTheme, UiEvent};
use amaterasu_ui::Patch;

/// Errors returned by platform backend operations.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BackendError {
    WindowCreationFailed(String),
    ControlOperationFailed(String),
    InvalidNode(u64),
    PlatformCallFailed(&'static str),
}

impl fmt::Display for BackendError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            BackendError::WindowCreationFailed(msg) => write!(f, "window creation failed: {msg}"),
            BackendError::ControlOperationFailed(msg) => {
                write!(f, "control operation failed: {msg}")
            }
            BackendError::InvalidNode(id) => write!(f, "invalid node id: {id}"),
            BackendError::PlatformCallFailed(op) => write!(f, "platform call failed: {op}"),
        }
    }
}

impl std::error::Error for BackendError {}

/// Abstraction over a native OS windowing backend or deterministic headless test driver.
pub trait PlatformBackend {
    /// Applies a sequence of reconciled UI patches to the underlying platform tree.
    fn apply_patches(&mut self, patches: &[Patch]) -> Result<(), BackendError>;

    /// Drains pending platform events since the previous poll.
    fn poll_events(&mut self) -> Vec<UiEvent>;

    /// Returns the active Per-Monitor DPI scale of the primary window.
    fn dpi(&self) -> DpiScale;

    /// Returns the current logical viewport size in DIPs.
    fn viewport(&self) -> Size;

    /// Returns the current Windows OS system theme polarity.
    fn system_theme(&self) -> SystemTheme;

    /// Returns the effective theme taking the window's `ThemeMode` into account.
    fn resolved_theme(&self) -> SystemTheme;

    /// Tears down native resources and unregisters shell hooks.
    fn shutdown(&mut self);
}
