use std::collections::{HashMap, VecDeque};

use amaterasu_core::{
    DpiScale, HotkeySpec, PhysicalRect, Rect, Size, SystemTheme, TrayIconSpec, UiEvent, WindowSpec,
};
use amaterasu_ui::{NativeProps, NodeId, Patch, WidgetKind};

use crate::backend::{BackendError, PlatformBackend};

/// Mirrored native node retained inside [`HeadlessBackend`] for inspection and testing.
#[derive(Debug, Clone)]
pub struct HeadlessNode {
    pub id: NodeId,
    pub parent: Option<NodeId>,
    pub key: Option<String>,
    pub kind: WidgetKind,
    pub props: NativeProps,
    pub logical_rect: Rect,
    pub physical_rect: PhysicalRect,
    pub children: Vec<NodeId>,
}

/// Deterministic in-memory backend enabling full UI, layout, DPI, and A11y testing without a GUI display.
pub struct HeadlessBackend {
    nodes: HashMap<NodeId, HeadlessNode>,
    root_id: Option<NodeId>,
    window_spec: WindowSpec,
    viewport: Size,
    dpi: DpiScale,
    system_theme: SystemTheme,
    tray_icon: Option<TrayIconSpec>,
    hotkeys: Vec<HotkeySpec>,
    patch_history_count: usize,
    pending_events: VecDeque<UiEvent>,
    is_shutdown: bool,
}

impl Default for HeadlessBackend {
    fn default() -> Self {
        Self::new()
    }
}

impl HeadlessBackend {
    /// Creates a new headless backend at 96 DPI and Light system theme.
    pub fn new() -> Self {
        let window_spec = WindowSpec::default();
        let viewport = Size::new(window_spec.width, window_spec.height);
        Self {
            nodes: HashMap::new(),
            root_id: None,
            window_spec,
            viewport,
            dpi: DpiScale::DEFAULT,
            system_theme: SystemTheme::Light,
            tray_icon: None,
            hotkeys: Vec::new(),
            patch_history_count: 0,
            pending_events: VecDeque::new(),
            is_shutdown: false,
        }
    }

    /// Configures initial simulated DPI before mounting.
    pub fn with_dpi(mut self, dpi: u32) -> Self {
        self.dpi = DpiScale::from_dpi(dpi);
        self
    }

    /// Configures initial simulated OS system theme before mounting.
    pub fn with_system_theme(mut self, theme: SystemTheme) -> Self {
        self.system_theme = theme;
        self
    }

    /// Returns the total number of patches applied over the backend's lifetime.
    pub fn patch_history_count(&self) -> usize {
        self.patch_history_count
    }

    /// Returns the total number of live native nodes.
    pub fn node_count(&self) -> usize {
        self.nodes.len()
    }

    /// Returns the root node ID if mounted.
    pub fn root_id(&self) -> Option<NodeId> {
        self.root_id
    }

    /// Returns a node by its [`NodeId`].
    pub fn node(&self, id: NodeId) -> Option<&HeadlessNode> {
        self.nodes.get(&id)
    }

    /// Finds a node by its reconciliation [`amaterasu_ui::WidgetKey`].
    pub fn find_by_key(&self, key: &str) -> Option<&HeadlessNode> {
        self.nodes
            .values()
            .find(|node| node.key.as_deref() == Some(key))
    }

    /// Finds a node by its effective UI Automation accessible label.
    pub fn find_by_a11y_label(&self, label: &str) -> Option<&HeadlessNode> {
        self.nodes
            .values()
            .find(|node| node.props.effective_a11y_label() == Some(label))
    }

    /// Returns the current [`WindowSpec`].
    pub fn window_spec(&self) -> &WindowSpec {
        &self.window_spec
    }

    /// Returns the currently registered system tray specification.
    pub fn tray_icon(&self) -> Option<&TrayIconSpec> {
        self.tray_icon.as_ref()
    }

    /// Returns the currently registered global hotkeys.
    pub fn hotkeys(&self) -> &[HotkeySpec] {
        &self.hotkeys
    }

    /// Returns whether [`PlatformBackend::shutdown`] has been invoked.
    pub fn is_shutdown(&self) -> bool {
        self.is_shutdown
    }

    /// Enqueues an arbitrary [`UiEvent`].
    pub fn push_event(&mut self, event: UiEvent) {
        self.pending_events.push_back(event);
    }

    /// Simulates clicking a button identified by `key`.
    pub fn simulate_click_key(&mut self, key: &str) -> Result<(), BackendError> {
        let id =
            self.find_by_key(key)
                .map(|n| n.id)
                .ok_or(BackendError::ControlOperationFailed(format!(
                    "no control with key '{key}'"
                )))?;
        if self.nodes.get(&id).is_some_and(|n| n.props.disabled) {
            return Ok(());
        }
        self.pending_events
            .push_back(UiEvent::Click { target: id.raw() });
        Ok(())
    }

    /// Simulates IME/text input on a `TextInput` identified by `key`.
    pub fn simulate_type_key(&mut self, key: &str, text: &str) -> Result<(), BackendError> {
        let id =
            self.find_by_key(key)
                .map(|n| n.id)
                .ok_or(BackendError::ControlOperationFailed(format!(
                    "no control with key '{key}'"
                )))?;
        if let Some(node) = self.nodes.get_mut(&id) {
            if node.props.disabled {
                return Ok(());
            }
            node.props.text = text.to_string();
        }
        self.pending_events.push_back(UiEvent::TextChanged {
            target: id.raw(),
            text: text.to_string(),
        });
        Ok(())
    }

    /// Simulates toggling a `Checkbox` identified by `key`.
    pub fn simulate_toggle_key(&mut self, key: &str) -> Result<bool, BackendError> {
        let id =
            self.find_by_key(key)
                .map(|n| n.id)
                .ok_or(BackendError::ControlOperationFailed(format!(
                    "no control with key '{key}'"
                )))?;
        let next_checked = {
            let node = self
                .nodes
                .get_mut(&id)
                .ok_or(BackendError::InvalidNode(id.raw()))?;
            if node.props.disabled {
                return Ok(node.props.checked);
            }
            node.props.checked = !node.props.checked;
            node.props.checked
        };
        self.pending_events.push_back(UiEvent::CheckedChanged {
            target: id.raw(),
            checked: next_checked,
        });
        Ok(next_checked)
    }

    /// Simulates selecting an item index in a `ListView` identified by `key`.
    pub fn simulate_select_key(&mut self, key: &str, index: usize) -> Result<(), BackendError> {
        let id =
            self.find_by_key(key)
                .map(|n| n.id)
                .ok_or(BackendError::ControlOperationFailed(format!(
                    "no control with key '{key}'"
                )))?;
        if let Some(node) = self.nodes.get_mut(&id) {
            if node.props.disabled {
                return Ok(());
            }
            node.props.selected_index = Some(index);
        }
        self.pending_events.push_back(UiEvent::ListSelected {
            target: id.raw(),
            index,
        });
        Ok(())
    }

    /// Simulates dragging a `Splitter` identified by `key` by `delta_dip` logical pixels.
    pub fn simulate_drag_key(&mut self, key: &str, delta_dip: f32) -> Result<(), BackendError> {
        let node = self
            .find_by_key(key)
            .ok_or(BackendError::ControlOperationFailed(format!(
                "no control with key '{key}'"
            )))?;
        if node.kind != WidgetKind::Splitter {
            return Err(BackendError::ControlOperationFailed(format!(
                "control '{key}' is not a splitter"
            )));
        }
        if node.props.disabled {
            return Ok(());
        }
        let target = node.id.raw();
        self.pending_events
            .push_back(UiEvent::SplitterDragged { target, delta_dip });
        self.pending_events
            .push_back(UiEvent::SplitterDragEnded { target });
        Ok(())
    }

    /// Simulates resizing the window viewport in DIPs.
    pub fn simulate_resize(&mut self, width: f32, height: f32) {
        self.viewport = Size::new(width, height);
        self.pending_events
            .push_back(UiEvent::WindowResized { width, height });
    }

    /// Simulates moving the window to a monitor with a different DPI (`WM_DPICHANGED`).
    pub fn simulate_dpi_change(&mut self, dpi: u32) {
        self.dpi = DpiScale::from_dpi(dpi);
        self.pending_events.push_back(UiEvent::DpiChanged {
            dpi: self.dpi.dpi(),
        });
    }

    /// Simulates switching the Windows OS theme (`WM_SETTINGCHANGE`).
    pub fn simulate_system_theme(&mut self, theme: SystemTheme) {
        self.system_theme = theme;
        self.pending_events
            .push_back(UiEvent::SystemThemeChanged { theme });
    }

    /// Simulates pressing a registered global hotkey (`WM_HOTKEY`).
    pub fn simulate_hotkey(&mut self, id: u32) {
        self.pending_events.push_back(UiEvent::HotkeyPressed { id });
    }

    /// Simulates clicking a system tray menu item.
    pub fn simulate_tray_menu(&mut self, id: u32) {
        self.pending_events
            .push_back(UiEvent::TrayMenuSelected { id });
    }
}

impl PlatformBackend for HeadlessBackend {
    fn apply_patches(&mut self, patches: &[Patch]) -> Result<(), BackendError> {
        self.patch_history_count += patches.len();
        for patch in patches {
            match patch {
                Patch::UpdateWindow(spec) => {
                    let initial_mount = self.root_id.is_none();
                    self.window_spec = spec.clone();
                    if initial_mount {
                        self.viewport = Size::new(spec.width, spec.height);
                    }
                }
                Patch::CreateNode {
                    id,
                    parent,
                    index,
                    kind,
                    props,
                    key,
                } => {
                    let node = HeadlessNode {
                        id: *id,
                        parent: *parent,
                        key: key.clone(),
                        kind: *kind,
                        props: props.clone(),
                        logical_rect: Rect::ZERO,
                        physical_rect: PhysicalRect::default(),
                        children: Vec::new(),
                    };
                    self.nodes.insert(*id, node);
                    if let Some(pid) = parent {
                        let parent_node = self
                            .nodes
                            .get_mut(pid)
                            .ok_or(BackendError::InvalidNode(pid.raw()))?;
                        let insert_at = (*index).min(parent_node.children.len());
                        parent_node.children.insert(insert_at, *id);
                    } else {
                        self.root_id = Some(*id);
                    }
                }
                Patch::UpdateProps { id, props } => {
                    let node = self
                        .nodes
                        .get_mut(id)
                        .ok_or(BackendError::InvalidNode(id.raw()))?;
                    node.props = props.clone();
                }
                Patch::SetLayout {
                    id,
                    logical_rect,
                    physical_rect,
                } => {
                    let node = self
                        .nodes
                        .get_mut(id)
                        .ok_or(BackendError::InvalidNode(id.raw()))?;
                    node.logical_rect = *logical_rect;
                    node.physical_rect = *physical_rect;
                }
                Patch::RemoveNode { id } => {
                    if let Some(removed) = self.nodes.remove(id) {
                        if let Some(pid) = removed.parent {
                            if let Some(parent_node) = self.nodes.get_mut(&pid) {
                                parent_node.children.retain(|c| c != id);
                            }
                        } else if self.root_id == Some(*id) {
                            self.root_id = None;
                        }
                    }
                }
                Patch::SyncTray(tray) => {
                    self.tray_icon = tray.clone();
                }
                Patch::SyncHotkeys(hotkeys) => {
                    self.hotkeys = hotkeys.clone();
                }
            }
        }
        Ok(())
    }

    fn poll_events(&mut self) -> Vec<UiEvent> {
        self.pending_events.drain(..).collect()
    }

    fn dpi(&self) -> DpiScale {
        self.dpi
    }

    fn viewport(&self) -> Size {
        self.viewport
    }

    fn system_theme(&self) -> SystemTheme {
        self.system_theme
    }

    fn resolved_theme(&self) -> SystemTheme {
        self.window_spec.theme_mode.resolve(self.system_theme)
    }

    fn shutdown(&mut self) {
        self.is_shutdown = true;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amaterasu_ui::{Reconciler, WindowView, button, label, v_stack};

    #[test]
    fn headless_backend_mounts_and_simulates_events() {
        let mut reconciler = Reconciler::new();
        let mut backend = HeadlessBackend::new().with_dpi(144);

        let view = WindowView::new(
            "Headless",
            400.0,
            300.0,
            v_stack()
                .padding(16.0)
                .child(label("Hello").key("lbl"))
                .child(button("Click Me").key("btn")),
        );

        let patches = reconciler.reconcile(&view, backend.viewport(), backend.dpi());
        backend.apply_patches(&patches).expect("apply patches");

        assert_eq!(backend.node_count(), 3);
        let btn = backend.find_by_key("btn").expect("button node");
        let btn_id = btn.id.raw();
        assert_eq!(btn.props.effective_a11y_label(), Some("Click Me"));
        assert_eq!(btn.physical_rect.x, 24); // 16 DIP * 1.5

        backend.simulate_click_key("btn").expect("click");
        let events = backend.poll_events();
        assert_eq!(events, vec![UiEvent::Click { target: btn_id }]);
    }
}
