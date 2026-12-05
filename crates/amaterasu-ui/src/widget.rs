use std::rc::Rc;

use amaterasu_core::{
    A11yProps, A11yRole, Backdrop, CornerStyle, Edges, HotkeySpec, Size, ThemeMode, TrayIconSpec,
    VisualVariant, WindowSpec,
};
use amaterasu_layout::{AlignItems, Dimension, FlexDirection, JustifyContent, LayoutStyle};

/// Stable unique identifier assigned to a mounted native control node.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct NodeId(pub u64);

impl NodeId {
    pub fn raw(self) -> u64 {
        self.0
    }
}

/// User-supplied reconciliation key for preserving native control identity across reorders.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct WidgetKey(pub String);

/// Native control種類 mapped to Win32 / Headless widgets.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum WidgetKind {
    Container,
    Label,
    Button,
    TextInput,
    Checkbox,
    ListView,
    Spacer,
    Divider,
    Splitter,
}

impl WidgetKind {
    /// Returns the default UI Automation accessibility role for this widget kind.
    pub fn a11y_role(self) -> A11yRole {
        match self {
            WidgetKind::Container => A11yRole::Container,
            WidgetKind::Label => A11yRole::Label,
            WidgetKind::Button => A11yRole::Button,
            WidgetKind::TextInput => A11yRole::TextInput,
            WidgetKind::Checkbox => A11yRole::Checkbox,
            WidgetKind::ListView => A11yRole::List,
            WidgetKind::Spacer => A11yRole::Spacer,
            WidgetKind::Divider | WidgetKind::Splitter => A11yRole::Separator,
        }
    }
}

/// Comparable native property snapshot sent to platform backends during reconciliation.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct NativeProps {
    pub text: String,
    pub placeholder: String,
    pub checked: bool,
    pub vertical: bool,
    pub items: Vec<String>,
    pub selected_index: Option<usize>,
    pub disabled: bool,
    pub corner_style: CornerStyle,
    pub variant: VisualVariant,
    pub surface_fill: bool,
    pub a11y: A11yProps,
}

impl NativeProps {
    /// Returns the accessible name announced by screen readers, falling back to `text`.
    pub fn effective_a11y_label(&self) -> Option<&str> {
        if let Some(label) = self.a11y.label.as_deref() {
            Some(label)
        } else if !self.text.is_empty() {
            Some(&self.text)
        } else if !self.placeholder.is_empty() {
            Some(&self.placeholder)
        } else {
            None
        }
    }
}

/// Callback invoked when a button is clicked.
pub type ClickHandler = Rc<dyn Fn()>;
/// Callback invoked when text input changes.
pub type TextChangeHandler = Rc<dyn Fn(&str)>;
/// Callback invoked when a checkbox state is toggled.
pub type ToggleHandler = Rc<dyn Fn(bool)>;
/// Callback invoked when a list item is selected.
pub type SelectHandler = Rc<dyn Fn(usize)>;
/// Callback invoked continuously while a splitter handle is dragged (delta in DIPs).
pub type DragHandler = Rc<dyn Fn(f32)>;
/// Callback invoked when a splitter drag gesture completes or loses capture.
pub type DragEndHandler = Rc<dyn Fn()>;

/// UI event callbacks attached to a [`ViewNode`].
#[derive(Clone, Default)]
pub struct EventHandlers {
    pub on_click: Option<ClickHandler>,
    pub on_change: Option<TextChangeHandler>,
    pub on_toggle: Option<ToggleHandler>,
    pub on_select: Option<SelectHandler>,
    pub on_drag: Option<DragHandler>,
    pub on_drag_end: Option<DragEndHandler>,
}

/// Declarative widget tree node.
#[derive(Clone)]
pub struct ViewNode {
    pub key: Option<WidgetKey>,
    pub kind: WidgetKind,
    pub props: NativeProps,
    pub style: LayoutStyle,
    pub handlers: EventHandlers,
    pub children: Vec<ViewNode>,
}

impl ViewNode {
    /// Creates a new node of the specified [`WidgetKind`].
    pub fn new(kind: WidgetKind) -> Self {
        Self {
            key: None,
            kind,
            props: NativeProps::default(),
            style: LayoutStyle::default(),
            handlers: EventHandlers::default(),
            children: Vec::new(),
        }
    }

    /// Assigns a stable reconciliation key.
    pub fn key(mut self, key: impl Into<String>) -> Self {
        self.key = Some(WidgetKey(key.into()));
        self
    }

    /// Replaces the entire Flexbox [`LayoutStyle`].
    pub fn style(mut self, style: LayoutStyle) -> Self {
        self.style = style;
        self
    }

    /// Sets uniform inner padding in DIPs.
    pub fn padding(mut self, value: f32) -> Self {
        self.style.padding = Edges::all(value);
        self
    }

    /// Sets explicit edge padding in DIPs.
    pub fn padding_edges(mut self, padding: Edges) -> Self {
        self.style.padding = padding;
        self
    }

    /// Sets uniform outer margin in DIPs.
    pub fn margin(mut self, value: f32) -> Self {
        self.style.margin = Edges::all(value);
        self
    }

    /// Sets spacing between child nodes in DIPs.
    pub fn gap(mut self, gap: f32) -> Self {
        self.style.gap = gap;
        self
    }

    /// Sets a fixed width in DIPs.
    pub fn width(mut self, width: f32) -> Self {
        self.style.width = Dimension::Px(width);
        self
    }

    /// Sets a percentage width relative to the parent container.
    pub fn width_percent(mut self, percent: f32) -> Self {
        self.style.width = Dimension::Percent(percent);
        self
    }

    /// Sets a fixed height in DIPs.
    pub fn height(mut self, height: f32) -> Self {
        self.style.height = Dimension::Px(height);
        self
    }

    /// Sets minimum width and height constraints in DIPs.
    pub fn min_size(mut self, min_width: f32, min_height: f32) -> Self {
        self.style.min_width = min_width;
        self.style.min_height = min_height;
        self
    }

    /// Sets Flexbox `flex-grow` factor.
    pub fn flex_grow(mut self, grow: f32) -> Self {
        self.style.flex_grow = grow;
        self
    }

    /// Sets main-axis alignment.
    pub fn justify_content(mut self, justify: JustifyContent) -> Self {
        self.style.justify_content = justify;
        self
    }

    /// Sets cross-axis alignment.
    pub fn align_items(mut self, align: AlignItems) -> Self {
        self.style.align_items = align;
        self
    }

    /// Sets placeholder text (for `TextInput`).
    pub fn placeholder(mut self, placeholder: impl Into<String>) -> Self {
        self.props.placeholder = placeholder.into();
        self
    }

    /// Sets the selected item index (for `ListView`).
    pub fn selected(mut self, index: Option<usize>) -> Self {
        self.props.selected_index = index;
        self
    }

    /// Sets the explicit UI Automation accessible name.
    pub fn a11y_label(mut self, label: impl Into<String>) -> Self {
        self.props.a11y.label = Some(label.into());
        self
    }

    /// Sets the UI Automation accessible description.
    pub fn a11y_description(mut self, description: impl Into<String>) -> Self {
        self.props.a11y.description = Some(description.into());
        self
    }

    /// Sets keyboard tab traversal order.
    pub fn tab_index(mut self, tab_index: i32) -> Self {
        self.props.a11y.tab_index = Some(tab_index);
        self
    }

    /// Enables or disables user interaction with this control.
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.props.disabled = disabled;
        self.props.a11y.disabled = disabled;
        self
    }

    /// Sets the corner curvature style for this control or surface container.
    pub fn corner_style(mut self, corner_style: CornerStyle) -> Self {
        self.props.corner_style = corner_style;
        self
    }

    /// Applies rounded corners with the given radius in DIPs.
    pub fn rounded(mut self, radius_dip: u16) -> Self {
        self.props.corner_style = CornerStyle::Rounded(radius_dip);
        self
    }

    /// Applies a capsule / pill corner shape.
    pub fn pill(mut self) -> Self {
        self.props.corner_style = CornerStyle::Pill;
        self
    }

    /// Applies a true circular shape with fixed width and height in DIPs.
    pub fn circle(mut self, diameter_dip: f32) -> Self {
        self.props.corner_style = CornerStyle::Circle;
        self.style.width = Dimension::Px(diameter_dip);
        self.style.height = Dimension::Px(diameter_dip);
        self.style.min_width = diameter_dip;
        self.style.min_height = diameter_dip;
        self
    }

    /// Reverts the control to sharp 90-degree corners.
    pub fn sharp(mut self) -> Self {
        self.props.corner_style = CornerStyle::Sharp;
        self
    }

    /// Sets the Fluent visual variant for this control.
    pub fn variant(mut self, variant: VisualVariant) -> Self {
        self.props.variant = variant;
        self
    }

    /// Applies the primary accent fill variant (`VisualVariant::Accent`).
    pub fn accent(mut self) -> Self {
        self.props.variant = VisualVariant::Accent;
        self
    }

    /// Applies the transparent hover-highlight variant (`VisualVariant::Subtle`).
    pub fn subtle(mut self) -> Self {
        self.props.variant = VisualVariant::Subtle;
        self
    }

    /// Applies the outlined border variant (`VisualVariant::Outline`).
    pub fn outline(mut self) -> Self {
        self.props.variant = VisualVariant::Outline;
        self
    }

    /// Enables a Fluent surface background fill for containers (`card`) or labels (`badge`).
    pub fn card_surface(mut self) -> Self {
        self.props.surface_fill = true;
        self
    }

    /// Attaches a click handler (for `Button`).
    pub fn on_click(mut self, handler: impl Fn() + 'static) -> Self {
        self.handlers.on_click = Some(Rc::new(handler));
        self
    }

    /// Attaches a text change handler (for `TextInput`).
    pub fn on_change(mut self, handler: impl Fn(&str) + 'static) -> Self {
        self.handlers.on_change = Some(Rc::new(handler));
        self
    }

    /// Attaches a toggle handler (for `Checkbox`).
    pub fn on_toggle(mut self, handler: impl Fn(bool) + 'static) -> Self {
        self.handlers.on_toggle = Some(Rc::new(handler));
        self
    }

    /// Attaches a selection handler (for `ListView`).
    pub fn on_select(mut self, handler: impl Fn(usize) + 'static) -> Self {
        self.handlers.on_select = Some(Rc::new(handler));
        self
    }

    /// Attaches a drag delta handler in DIPs (for `Splitter`).
    pub fn on_drag(mut self, handler: impl Fn(f32) + 'static) -> Self {
        self.handlers.on_drag = Some(Rc::new(handler));
        self
    }

    /// Attaches a drag completion handler (for `Splitter`).
    pub fn on_drag_end(mut self, handler: impl Fn() + 'static) -> Self {
        self.handlers.on_drag_end = Some(Rc::new(handler));
        self
    }

    /// Appends a single child node.
    pub fn child(mut self, child: ViewNode) -> Self {
        self.children.push(child);
        self
    }

    /// Appends multiple child nodes.
    pub fn children<I>(mut self, children: I) -> Self
    where
        I: IntoIterator<Item = ViewNode>,
    {
        self.children.extend(children);
        self
    }

    /// Computes intrinsic DIP dimensions for layout measurement.
    pub(crate) fn intrinsic_size(&self) -> Size {
        let text_width = (self.props.text.chars().count() as f32 * 8.0).max(48.0);
        match self.kind {
            WidgetKind::Container => Size::ZERO,
            WidgetKind::Label => {
                if self.props.surface_fill {
                    Size::new((text_width + 20.0).max(56.0), 26.0)
                } else {
                    Size::new(text_width, 24.0)
                }
            }
            WidgetKind::Button => match self.props.corner_style {
                CornerStyle::Circle => Size::new(36.0, 36.0),
                CornerStyle::Pill => Size::new((text_width + 34.0).max(92.0), 36.0),
                CornerStyle::Rounded(_) | CornerStyle::Sharp => {
                    Size::new((text_width + 24.0).max(88.0), 34.0)
                }
            },
            WidgetKind::TextInput => Size::new(180.0, 34.0),
            WidgetKind::Checkbox => Size::new((text_width + 28.0).max(100.0), 28.0),
            WidgetKind::ListView => {
                let rows = self.props.items.len().max(3) as f32;
                Size::new(220.0, (rows * 26.0).min(240.0))
            }
            WidgetKind::Spacer => Size::ZERO,
            WidgetKind::Divider => Size::new(1.0, 1.0),
            WidgetKind::Splitter => {
                if self.props.vertical {
                    Size::new(8.0, 24.0)
                } else {
                    Size::new(24.0, 8.0)
                }
            }
        }
    }
}

/// Vertical stack container (`FlexDirection::Column`).
pub fn v_stack() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Container);
    node.style.direction = FlexDirection::Column;
    node
}

/// Horizontal stack container (`FlexDirection::Row`).
pub fn h_stack() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Container);
    node.style.direction = FlexDirection::Row;
    node
}

/// Rounded Fluent surface card container (`v_stack` with 12 DIP radius and 16 DIP padding).
pub fn card() -> ViewNode {
    v_stack().rounded(12).card_surface().padding(16.0)
}

/// Native static text label (`STATIC`).
pub fn label(text: impl Into<String>) -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Label);
    node.props.text = text.into();
    node
}

/// Pill-shaped status badge backed by a surface-filled label.
pub fn badge(text: impl Into<String>) -> ViewNode {
    label(text).pill().card_surface()
}

/// Native push button (`BUTTON`) with modern 6 DIP rounded corners by default.
pub fn button(text: impl Into<String>) -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Button);
    node.props.text = text.into();
    node.props.corner_style = CornerStyle::Rounded(6);
    node
}

/// Capsule / pill-shaped push button.
pub fn pill_button(text: impl Into<String>) -> ViewNode {
    button(text).pill()
}

/// Circular push button with a fixed DIP diameter.
pub fn circle_button(text: impl Into<String>, diameter_dip: f32) -> ViewNode {
    button(text).circle(diameter_dip)
}

/// Native IME-enabled text edit control (`EDIT`).
pub fn text_input(value: impl Into<String>) -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::TextInput);
    node.props.text = value.into();
    node.props.corner_style = CornerStyle::Rounded(6);
    node
}

/// Native checkbox control (`BS_AUTOCHECKBOX`).
pub fn checkbox(label: impl Into<String>, checked: bool) -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Checkbox);
    node.props.text = label.into();
    node.props.checked = checked;
    node.props.corner_style = CornerStyle::Rounded(5);
    node
}

/// Native list box / list view control (`LISTBOX`).
pub fn list_view<I, S>(items: I) -> ViewNode
where
    I: IntoIterator<Item = S>,
    S: Into<String>,
{
    let mut node = ViewNode::new(WidgetKind::ListView);
    node.props.items = items.into_iter().map(Into::into).collect();
    node
}

/// Flexible spacer that expands to absorb remaining main-axis space.
pub fn spacer() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Spacer);
    node.style.flex_grow = 1.0;
    node.style.flex_shrink = 0.0;
    node
}

/// Horizontal or vertical hairline separator.
pub fn divider() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Divider);
    node.style.height = Dimension::Px(1.0);
    node.style.min_height = 1.0;
    node.style.flex_shrink = 0.0;
    node
}

/// Vertical bar splitter dividing left/right panes inside an [`h_stack`].
pub fn v_splitter() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Splitter);
    node.props.vertical = true;
    node.style.width = Dimension::Px(8.0);
    node.style.min_width = 8.0;
    node.style.flex_shrink = 0.0;
    node
}

/// Horizontal bar splitter dividing top/bottom panes inside a [`v_stack`].
pub fn h_splitter() -> ViewNode {
    let mut node = ViewNode::new(WidgetKind::Splitter);
    node.props.vertical = false;
    node.style.height = Dimension::Px(8.0);
    node.style.min_height = 8.0;
    node.style.flex_shrink = 0.0;
    node
}

/// Complete declarative description of an application window and OS shell integrations.
#[derive(Clone)]
pub struct WindowView {
    pub window: WindowSpec,
    pub root: ViewNode,
    pub tray: Option<TrayIconSpec>,
    pub hotkeys: Vec<HotkeySpec>,
}

impl WindowView {
    /// Creates a new window view with default Windows 11 Mica and System theme settings.
    pub fn new(title: impl Into<String>, width: f32, height: f32, root: ViewNode) -> Self {
        Self {
            window: WindowSpec::new(title, width, height),
            root,
            tray: None,
            hotkeys: Vec::new(),
        }
    }

    pub fn backdrop(mut self, backdrop: Backdrop) -> Self {
        self.window.backdrop = backdrop;
        self
    }

    pub fn theme_mode(mut self, mode: ThemeMode) -> Self {
        self.window.theme_mode = mode;
        self
    }

    pub fn resizable(mut self, resizable: bool) -> Self {
        self.window.resizable = resizable;
        self
    }

    pub fn min_size(mut self, width: f32, height: f32) -> Self {
        self.window.min_size = Some(Size::new(width, height));
        self
    }

    pub fn tray(mut self, tray: TrayIconSpec) -> Self {
        self.tray = Some(tray);
        self
    }

    pub fn hotkey(mut self, hotkey: HotkeySpec) -> Self {
        self.hotkeys.push(hotkey);
        self
    }
}
