//! Core reactive primitives, Per-Monitor DPI v2 geometry, Windows 11 Fluent tokens,
//! SDF rounded shape rasterization, UI Automation accessibility metadata, and thread-safe
//! event dispatch for Amaterasu.
//!
//! # Example
//!
//! ```rust
//! use amaterasu_core::{Computed, DpiScale, Dip, PhysicalPx, Signal};
//!
//! let count = Signal::new(2);
//! let c = count.clone();
//! let doubled = Computed::new(move || c.get() * 2);
//! assert_eq!(doubled.get(), 4);
//!
//! count.set(5);
//! assert_eq!(doubled.get(), 10);
//!
//! let dpi_150 = DpiScale::from_dpi(144);
//! assert_eq!(dpi_150.to_physical(Dip::new(100.0)), PhysicalPx(150));
//! ```

pub mod a11y;
pub mod dispatch;
pub mod event;
pub mod geometry;
pub mod paint;
pub mod reactive;
pub mod theme;

pub use a11y::{A11yProps, A11yRole};
pub use dispatch::Dispatcher;
pub use event::{HotkeySpec, Modifiers, TrayIconSpec, TrayMenuItem, UiEvent, WindowSpec};
pub use geometry::{Dip, DpiScale, Edges, PhysicalPx, PhysicalRect, Point, Rect, Size};
pub use paint::{RoundedShapeSpec, rasterize_rounded_shape};
pub use reactive::{Computed, DirtyFlag, ReactiveScope, Signal, Subscription, reactive_generation};
pub use theme::{
    Backdrop, Color, ControlPalette, ControlState, CornerStyle, FluentTokens, SystemTheme,
    ThemeMode, VisualVariant,
};
