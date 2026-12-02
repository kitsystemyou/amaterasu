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
        A11yProps, A11yRole, Backdrop, Color, Computed, Dip, Dispatcher, DpiScale, Edges,
        FluentTokens, HotkeySpec, Modifiers, PhysicalPx, PhysicalRect, Point, ReactiveScope, Rect,
        Signal, Size, SystemTheme, ThemeMode, TrayIconSpec, TrayMenuItem, UiEvent, WindowSpec,
    };
    pub use amaterasu_layout::{AlignItems, Dimension, FlexDirection, JustifyContent, LayoutStyle};
    pub use amaterasu_ui::{
        NodeId, Patch, ViewNode, WidgetKey, WidgetKind, WindowView, button, checkbox, divider,
        h_stack, label, list_view, spacer, text_input, v_stack,
    };
}
