//! Declarative native widgets and virtual HWND tree reconciler for Amaterasu.
//!
//! Provides ergonomic builders ([`v_stack`], [`h_stack`], [`card`], [`label`], [`badge`],
//! [`button`], [`pill_button`], [`circle_button`], [`text_input`], [`checkbox`],
//! [`list_view`], [`spacer`], [`divider`], [`v_splitter`], [`h_splitter`]) and
//! [`Reconciler`] for emitting minimal [`Patch`] streams.

pub mod reconciler;
pub mod widget;

pub use reconciler::{Patch, Reconciler};
pub use widget::{
    ClickHandler, DragEndHandler, DragHandler, EventHandlers, NativeProps, NodeId, SelectHandler,
    TextChangeHandler, ToggleHandler, ViewNode, WidgetKey, WidgetKind, WindowView, badge, button,
    card, checkbox, circle_button, divider, h_splitter, h_stack, label, list_view, pill_button,
    spacer, text_input, v_splitter, v_stack,
};
