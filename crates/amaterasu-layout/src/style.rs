use amaterasu_core::Edges;

/// Dimension constraint along a layout axis.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub enum Dimension {
    #[default]
    Auto,
    Px(f32),
    Percent(f32),
}

impl Dimension {
    pub fn resolve(self, available: f32, fallback: f32) -> f32 {
        match self {
            Dimension::Auto => fallback,
            Dimension::Px(px) => px.max(0.0),
            Dimension::Percent(pct) => (available * (pct / 100.0)).max(0.0),
        }
    }
}

/// Primary layout axis of a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FlexDirection {
    Row,
    #[default]
    Column,
}

/// Main-axis distribution of children within a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum JustifyContent {
    #[default]
    Start,
    Center,
    End,
    SpaceBetween,
    SpaceAround,
}

/// Cross-axis alignment of children within a container.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlignItems {
    Start,
    Center,
    End,
    #[default]
    Stretch,
}

/// Declarative Flexbox layout style for a widget node.
#[derive(Debug, Clone, PartialEq)]
pub struct LayoutStyle {
    pub direction: FlexDirection,
    pub width: Dimension,
    pub height: Dimension,
    pub min_width: f32,
    pub min_height: f32,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub gap: f32,
    pub padding: Edges,
    pub margin: Edges,
    pub justify_content: JustifyContent,
    pub align_items: AlignItems,
}

impl Default for LayoutStyle {
    fn default() -> Self {
        Self {
            direction: FlexDirection::Column,
            width: Dimension::Auto,
            height: Dimension::Auto,
            min_width: 0.0,
            min_height: 0.0,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            gap: 0.0,
            padding: Edges::ZERO,
            margin: Edges::ZERO,
            justify_content: JustifyContent::Start,
            align_items: AlignItems::Stretch,
        }
    }
}
