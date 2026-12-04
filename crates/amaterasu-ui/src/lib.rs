//! Declarative native widgets and virtual HWND tree reconciler for Amaterasu.
//!
//! Provides ergonomic builders ([`v_stack`], [`h_stack`], [`label`], [`button`],
//! [`text_input`], [`checkbox`], [`list_view`], [`spacer`], [`divider`]) and
//! [`Reconciler`] for emitting minimal [`Patch`] streams.

pub mod reconciler;
pub mod widget;

pub use reconciler::{Patch, Reconciler};
pub use widget::{
    EventHandlers, NativeProps, NodeId, ViewNode, WidgetKey, WidgetKind, WindowView, button,
    checkbox, divider, h_splitter, h_stack, label, list_view, spacer, text_input, v_splitter,
    v_stack,
};
