use std::collections::{HashMap, HashSet};

use amaterasu_core::{
    DpiScale, HotkeySpec, PhysicalRect, Rect, Size, TrayIconSpec, UiEvent, WindowSpec,
};
use amaterasu_layout::{LayoutNode, compute_layout};

use crate::widget::{EventHandlers, NativeProps, NodeId, ViewNode, WidgetKind, WindowView};

/// Atomic mutation emitted by [`Reconciler`] and executed by a platform backend.
#[derive(Debug, Clone, PartialEq)]
pub enum Patch {
    UpdateWindow(WindowSpec),
    CreateNode {
        id: NodeId,
        parent: Option<NodeId>,
        index: usize,
        kind: WidgetKind,
        props: NativeProps,
        key: Option<String>,
    },
    UpdateProps {
        id: NodeId,
        props: NativeProps,
    },
    SetLayout {
        id: NodeId,
        logical_rect: Rect,
        physical_rect: PhysicalRect,
    },
    RemoveNode {
        id: NodeId,
    },
    SyncTray(Option<TrayIconSpec>),
    SyncHotkeys(Vec<HotkeySpec>),
}

#[derive(Clone)]
struct ReconciledNode {
    id: NodeId,
    key: Option<String>,
    kind: WidgetKind,
    props: NativeProps,
    children: Vec<ReconciledNode>,
}

/// Diffs declarative [`WindowView`] trees into minimal native [`Patch`] instructions.
#[derive(Default)]
pub struct Reconciler {
    next_id: u64,
    prev_window: Option<WindowSpec>,
    prev_tray: Option<Option<TrayIconSpec>>,
    prev_hotkeys: Option<Vec<HotkeySpec>>,
    prev_root: Option<ReconciledNode>,
    prev_rects: HashMap<NodeId, (Rect, PhysicalRect)>,
    handlers: HashMap<NodeId, EventHandlers>,
}

impl Reconciler {
    /// Creates a fresh reconciler.
    pub fn new() -> Self {
        Self {
            next_id: 1,
            ..Default::default()
        }
    }

    fn alloc_id(&mut self) -> NodeId {
        let id = NodeId(self.next_id);
        self.next_id += 1;
        id
    }

    /// Reconciles `view` against the previous tree, computes Flexbox layout, and returns patches.
    pub fn reconcile(&mut self, view: &WindowView, viewport: Size, dpi: DpiScale) -> Vec<Patch> {
        let mut patches = Vec::new();

        if self.prev_window.as_ref() != Some(&view.window) {
            patches.push(Patch::UpdateWindow(view.window.clone()));
            self.prev_window = Some(view.window.clone());
        }

        if self.prev_tray.as_ref() != Some(&view.tray) {
            patches.push(Patch::SyncTray(view.tray.clone()));
            self.prev_tray = Some(view.tray.clone());
        }

        if self.prev_hotkeys.as_ref() != Some(&view.hotkeys) {
            patches.push(Patch::SyncHotkeys(view.hotkeys.clone()));
            self.prev_hotkeys = Some(view.hotkeys.clone());
        }

        let mut next_handlers = HashMap::new();
        let prev_root = self.prev_root.take();
        let next_root = match prev_root {
            None => self.mount_subtree(&view.root, None, 0, &mut patches, &mut next_handlers),
            Some(old) => {
                if old.kind == view.root.kind
                    && old.key == view.root.key.as_ref().map(|k| k.0.clone())
                {
                    self.diff_node(old, &view.root, &mut patches, &mut next_handlers)
                } else {
                    self.remove_subtree(&old, &mut patches);
                    self.mount_subtree(&view.root, None, 0, &mut patches, &mut next_handlers)
                }
            }
        };

        let layout_tree = build_layout_tree(&next_root, &view.root);
        let layout_result = compute_layout(&layout_tree, viewport);
        emit_layout_patches(
            &next_root,
            &layout_result,
            dpi,
            &mut self.prev_rects,
            &mut patches,
        );

        self.prev_root = Some(next_root);
        self.handlers = next_handlers;
        patches
    }

    /// Dispatches a backend [`UiEvent`] to the matching widget callback if registered.
    ///
    /// Returns `true` if a widget callback handled the event.
    pub fn dispatch_event(&self, event: &UiEvent) -> bool {
        match event {
            UiEvent::Click { target } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_click.as_ref())
                {
                    cb();
                    return true;
                }
            }
            UiEvent::TextChanged { target, text } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_change.as_ref())
                {
                    cb(text);
                    return true;
                }
            }
            UiEvent::CheckedChanged { target, checked } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_toggle.as_ref())
                {
                    cb(*checked);
                    return true;
                }
            }
            UiEvent::ListSelected { target, index } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_select.as_ref())
                {
                    cb(*index);
                    return true;
                }
            }
            UiEvent::SplitterDragged { target, delta_dip } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_drag.as_ref())
                {
                    cb(*delta_dip);
                    return true;
                }
            }
            UiEvent::SplitterDragEnded { target } => {
                if let Some(cb) = self
                    .handlers
                    .get(&NodeId(*target))
                    .and_then(|h| h.on_drag_end.as_ref())
                {
                    cb();
                    return true;
                }
            }
            UiEvent::WindowResized { .. }
            | UiEvent::DpiChanged { .. }
            | UiEvent::SystemThemeChanged { .. }
            | UiEvent::HotkeyPressed { .. }
            | UiEvent::TrayMenuSelected { .. }
            | UiEvent::CloseRequested => {}
        }
        false
    }

    fn mount_subtree(
        &mut self,
        node: &ViewNode,
        parent: Option<NodeId>,
        index: usize,
        patches: &mut Vec<Patch>,
        handlers: &mut HashMap<NodeId, EventHandlers>,
    ) -> ReconciledNode {
        let id = self.alloc_id();
        let key = node.key.as_ref().map(|k| k.0.clone());
        patches.push(Patch::CreateNode {
            id,
            parent,
            index,
            kind: node.kind,
            props: node.props.clone(),
            key: key.clone(),
        });
        handlers.insert(id, node.handlers.clone());

        let mut children = Vec::with_capacity(node.children.len());
        for (child_idx, child) in node.children.iter().enumerate() {
            children.push(self.mount_subtree(child, Some(id), child_idx, patches, handlers));
        }

        ReconciledNode {
            id,
            key,
            kind: node.kind,
            props: node.props.clone(),
            children,
        }
    }

    fn remove_subtree(&mut self, node: &ReconciledNode, patches: &mut Vec<Patch>) {
        for child in &node.children {
            self.remove_subtree(child, patches);
        }
        self.prev_rects.remove(&node.id);
        patches.push(Patch::RemoveNode { id: node.id });
    }

    fn diff_node(
        &mut self,
        old: ReconciledNode,
        new: &ViewNode,
        patches: &mut Vec<Patch>,
        handlers: &mut HashMap<NodeId, EventHandlers>,
    ) -> ReconciledNode {
        let id = old.id;
        if old.props != new.props {
            patches.push(Patch::UpdateProps {
                id,
                props: new.props.clone(),
            });
        }
        handlers.insert(id, new.handlers.clone());

        let mut old_children = old.children;
        let mut used_old = vec![false; old_children.len()];
        let mut keyed_old: HashMap<String, usize> = HashMap::new();
        for (idx, child) in old_children.iter().enumerate() {
            if let Some(ref k) = child.key {
                keyed_old.insert(k.clone(), idx);
            }
        }

        // First pass: determine which old children are reused by key or positional match.
        let mut matched_indices: Vec<Option<usize>> = vec![None; new.children.len()];
        for (new_idx, new_child) in new.children.iter().enumerate() {
            if let Some(ref key) = new_child.key {
                if let Some(&old_idx) = keyed_old.get(&key.0) {
                    if !used_old[old_idx] && old_children[old_idx].kind == new_child.kind {
                        used_old[old_idx] = true;
                        matched_indices[new_idx] = Some(old_idx);
                    }
                }
            } else if new_idx < old_children.len()
                && !used_old[new_idx]
                && old_children[new_idx].key.is_none()
                && old_children[new_idx].kind == new_child.kind
            {
                used_old[new_idx] = true;
                matched_indices[new_idx] = Some(new_idx);
            }
        }

        // Remove all unmatched old children before creating new ones.
        let mut dummy_slots: Vec<Option<ReconciledNode>> =
            old_children.drain(..).map(Some).collect();
        let removed_ids: HashSet<usize> = (0..dummy_slots.len())
            .filter(|idx| !used_old[*idx])
            .collect();
        for idx in removed_ids {
            if let Some(removed) = dummy_slots[idx].take() {
                self.remove_subtree(&removed, patches);
            }
        }

        let mut next_children = Vec::with_capacity(new.children.len());
        for (new_idx, new_child) in new.children.iter().enumerate() {
            if let Some(old_idx) = matched_indices[new_idx] {
                let matched = dummy_slots[old_idx]
                    .take()
                    .expect("matched old child must only be consumed once");
                next_children.push(self.diff_node(matched, new_child, patches, handlers));
            } else {
                next_children.push(self.mount_subtree(
                    new_child,
                    Some(id),
                    new_idx,
                    patches,
                    handlers,
                ));
            }
        }

        ReconciledNode {
            id,
            key: new.key.as_ref().map(|k| k.0.clone()),
            kind: new.kind,
            props: new.props.clone(),
            children: next_children,
        }
    }
}

fn build_layout_tree(reconciled: &ReconciledNode, view: &ViewNode) -> LayoutNode {
    let children = reconciled
        .children
        .iter()
        .zip(view.children.iter())
        .map(|(r, v)| build_layout_tree(r, v))
        .collect();
    LayoutNode::new(
        reconciled.id.raw(),
        view.style.clone(),
        view.intrinsic_size(),
    )
    .with_children(children)
}

fn emit_layout_patches(
    node: &ReconciledNode,
    layout: &amaterasu_layout::LayoutResult,
    dpi: DpiScale,
    prev_rects: &mut HashMap<NodeId, (Rect, PhysicalRect)>,
    patches: &mut Vec<Patch>,
) {
    if let (Some(logical_rect), Some(physical_rect)) = (
        layout.rect(node.id.raw()),
        layout.physical_rect(node.id.raw(), dpi),
    ) {
        let entry = (logical_rect, physical_rect);
        if prev_rects.get(&node.id) != Some(&entry) {
            prev_rects.insert(node.id, entry);
            patches.push(Patch::SetLayout {
                id: node.id,
                logical_rect,
                physical_rect,
            });
        }
    }
    for child in &node.children {
        emit_layout_patches(child, layout, dpi, prev_rects, patches);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::widget::{button, label, v_stack};
    use std::cell::Cell;
    use std::rc::Rc;

    #[test]
    fn minimal_diff_on_prop_update_and_keyed_removal() {
        let mut reconciler = Reconciler::new();
        let clicks = Rc::new(Cell::new(0));
        let clicks_clone = Rc::clone(&clicks);

        let build_view = |count: i32, include_first: bool| {
            let mut root = v_stack().padding(16.0).gap(8.0);
            if include_first {
                root = root.child(label("Header").key("header"));
            }
            root = root.child(label(format!("Count: {count}")).key("counter"));
            let c = Rc::clone(&clicks_clone);
            root = root.child(
                button("Increment")
                    .key("inc-btn")
                    .on_click(move || c.set(c.get() + 1)),
            );
            WindowView::new("Test", 400.0, 300.0, root)
        };

        let viewport = Size::new(400.0, 300.0);
        let dpi = DpiScale::DEFAULT;

        let p1 = reconciler.reconcile(&build_view(0, true), viewport, dpi);
        assert!(p1.iter().any(|p| matches!(p, Patch::CreateNode { .. })));

        // Find button id from initial mount patches.
        let btn_id = p1
            .iter()
            .find_map(|p| match p {
                Patch::CreateNode { id, key, .. } if key.as_deref() == Some("inc-btn") => Some(*id),
                _ => None,
            })
            .expect("button id must exist");

        assert!(reconciler.dispatch_event(&UiEvent::Click {
            target: btn_id.raw()
        }));
        assert_eq!(clicks.get(), 1);

        // Update only counter text: should emit UpdateProps and NOT CreateNode/RemoveNode.
        let p2 = reconciler.reconcile(&build_view(1, true), viewport, dpi);
        assert!(!p2.iter().any(|p| matches!(p, Patch::CreateNode { .. })));
        assert!(!p2.iter().any(|p| matches!(p, Patch::RemoveNode { .. })));
        assert!(p2.iter().any(|p| matches!(p, Patch::UpdateProps { .. })));

        // Remove keyed "header": should remove header only, keeping counter and inc-btn alive.
        let p3 = reconciler.reconcile(&build_view(1, false), viewport, dpi);
        let removed_count = p3
            .iter()
            .filter(|p| matches!(p, Patch::RemoveNode { .. }))
            .count();
        assert_eq!(removed_count, 1);
        assert!(!p3.iter().any(|p| matches!(p, Patch::CreateNode { .. })));
        // Layout should update for surviving children.
        assert!(
            p3.iter()
                .any(|p| matches!(p, Patch::SetLayout { id, .. } if *id == btn_id))
        );
    }

    #[test]
    fn rounded_styles_and_variants_emit_update_props() {
        use crate::widget::{badge, card, circle_button, pill_button};
        use amaterasu_core::{CornerStyle, VisualVariant};

        let mut reconciler = Reconciler::new();
        let viewport = Size::new(400.0, 300.0);
        let dpi = DpiScale::DEFAULT;

        let build = |accent: bool| {
            let play = if accent {
                circle_button("▶", 40.0).key("play").accent()
            } else {
                circle_button("▶", 40.0).key("play").subtle()
            };
            let root = card()
                .key("card")
                .child(badge("Ready").key("badge"))
                .child(pill_button("Generate").key("gen").outline())
                .child(play);
            WindowView::new("Rounded", 400.0, 300.0, root)
        };

        let p1 = reconciler.reconcile(&build(false), viewport, dpi);
        assert!(p1.iter().any(|p| matches!(
            p,
            Patch::CreateNode { key, props, .. }
                if key.as_deref() == Some("gen")
                    && props.corner_style == CornerStyle::Pill
                    && props.variant == VisualVariant::Outline
        )));
        assert!(p1.iter().any(|p| matches!(
            p,
            Patch::CreateNode { key, props, .. }
                if key.as_deref() == Some("badge")
                    && props.corner_style == CornerStyle::Pill
                    && props.surface_fill
        )));

        let p2 = reconciler.reconcile(&build(true), viewport, dpi);
        assert!(!p2.iter().any(|p| matches!(p, Patch::CreateNode { .. })));
        assert!(p2.iter().any(|p| matches!(
            p,
            Patch::UpdateProps { props, .. }
                if props.corner_style == CornerStyle::Circle
                    && props.variant == VisualVariant::Accent
        )));
    }
}
