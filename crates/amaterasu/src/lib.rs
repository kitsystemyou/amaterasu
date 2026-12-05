//! **Amaterasu** — Declarative, reactive, zero-WebView Windows native app framework in Rust.
//!
//! Amaterasu drives native Win32 controls through a virtual tree reconciler so applications
//! keep full Japanese IME and UI Automation support, minimal binary size, and Windows 11
//! integration (`Mica`, `Acrylic`, dark mode, Per-Monitor DPI v2, tray icon, global hotkeys)
//! while remaining fully testable via [`TestSession`] on any OS.
//!
//! # Quick Start
//!
//! ```rust
//! use amaterasu::prelude::*;
//!
//! let count = Signal::new(0);
//! let app = App::new(count, |count, _ctx| {
//!     let inc = count.clone();
//!     WindowView::new(
//!         "Counter",
//!         320.0,
//!         200.0,
//!         v_stack()
//!             .padding(16.0)
//!             .child(label(format!("Count: {}", count.get())).key("lbl"))
//!             .child(button("+1").key("inc").on_click(move || inc.update(|n| *n += 1))),
//!     )
//! });
//!
//! let mut session = app.mount_headless();
//! session.click("inc");
//! assert_eq!(session.node("lbl").unwrap().props.text, "Count: 1");
//! ```

pub mod app;

pub use amaterasu_backend as backend;
pub use amaterasu_core as core;
pub use amaterasu_layout as layout;
pub use amaterasu_ui as ui;

pub use app::{App, MountedApp, RenderContext, TestSession};

/// Convenient imports for building Amaterasu applications.
pub mod prelude {
    pub use crate::app::{App, MountedApp, RenderContext, TestSession};
    pub use amaterasu_backend::{BackendError, HeadlessBackend, HeadlessNode, PlatformBackend};
    pub use amaterasu_core::{
        A11yProps, A11yRole, Backdrop, Color, Computed, ControlPalette, ControlState, CornerStyle,
        Dip, Dispatcher, DpiScale, Edges, FluentTokens, HotkeySpec, Modifiers, PhysicalPx,
        PhysicalRect, Point, ReactiveScope, Rect, RoundedShapeSpec, Signal, Size, SystemTheme,
        ThemeMode, TrayIconSpec, TrayMenuItem, UiEvent, VisualVariant, WindowSpec,
        rasterize_rounded_shape,
    };
    pub use amaterasu_layout::{AlignItems, Dimension, FlexDirection, JustifyContent, LayoutStyle};
    pub use amaterasu_ui::{
        ClickHandler, DragEndHandler, DragHandler, NodeId, Patch, SelectHandler, TextChangeHandler,
        ToggleHandler, ViewNode, WidgetKey, WidgetKind, WindowView, badge, button, card, checkbox,
        circle_button, divider, h_splitter, h_stack, label, list_view, pill_button, spacer,
        text_input, v_splitter, v_stack,
    };
}
