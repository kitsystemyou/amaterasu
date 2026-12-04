use std::collections::HashMap;

use amaterasu_core::{DpiScale, PhysicalRect, Rect, Size};

use crate::style::{AlignItems, Dimension, FlexDirection, JustifyContent, LayoutStyle};

/// Input node describing a widget's layout constraints and child hierarchy.
#[derive(Debug, Clone)]
pub struct LayoutNode {
    pub id: u64,
    pub style: LayoutStyle,
    pub intrinsic_size: Size,
    pub children: Vec<LayoutNode>,
}

impl LayoutNode {
    pub fn new(id: u64, style: LayoutStyle, intrinsic_size: Size) -> Self {
        Self {
            id,
            style,
            intrinsic_size,
            children: Vec::new(),
        }
    }

    pub fn with_children(mut self, children: Vec<LayoutNode>) -> Self {
        self.children = children;
        self
    }
}

/// Computed layout rectangles in device-independent pixels (DIP).
#[derive(Debug, Clone, Default)]
pub struct LayoutResult {
    rects: HashMap<u64, Rect>,
}

impl LayoutResult {
    /// Returns the computed logical rectangle (DIP) for the given node ID.
    pub fn rect(&self, id: u64) -> Option<Rect> {
        self.rects.get(&id).copied()
    }

    /// Returns the computed physical rectangle scaled for the given DPI context.
    pub fn physical_rect(&self, id: u64, dpi: DpiScale) -> Option<PhysicalRect> {
        self.rect(id).map(|r| dpi.rect_to_physical(r))
    }

    /// Returns all computed rectangles keyed by node ID.
    pub fn iter(&self) -> impl Iterator<Item = (u64, Rect)> + '_ {
        self.rects.iter().map(|(&id, &rect)| (id, rect))
    }
}

/// Computes Flexbox layout for `root` inside `viewport` (in DIPs).
pub fn compute_layout(root: &LayoutNode, viewport: Size) -> LayoutResult {
    let mut result = LayoutResult::default();
    let root_w = match root.style.width {
        Dimension::Auto => viewport.width,
        dim => dim.resolve(viewport.width, viewport.width),
    }
    .max(root.style.min_width);
    let root_h = match root.style.height {
        Dimension::Auto => viewport.height,
        dim => dim.resolve(viewport.height, viewport.height),
    }
    .max(root.style.min_height);

    let root_rect = Rect::new(
        root.style.margin.left,
        root.style.margin.top,
        (root_w - root.style.margin.horizontal()).max(0.0),
        (root_h - root.style.margin.vertical()).max(0.0),
    );
    layout_node(root, root_rect, &mut result);
    result
}

fn measure_intrinsic(node: &LayoutNode, available: Size) -> Size {
    if node.children.is_empty() {
        let w = match node.style.width {
            Dimension::Auto => node.intrinsic_size.width,
            dim => dim.resolve(available.width, node.intrinsic_size.width),
        };
        let h = match node.style.height {
            Dimension::Auto => node.intrinsic_size.height,
            dim => dim.resolve(available.height, node.intrinsic_size.height),
        };
        return Size::new(w.max(node.style.min_width), h.max(node.style.min_height));
    }

    let inner_avail = Size::new(
        (available.width - node.style.padding.horizontal()).max(0.0),
        (available.height - node.style.padding.vertical()).max(0.0),
    );

    let mut main_sum = 0.0_f32;
    let mut cross_max = 0.0_f32;
    let child_count = node.children.len();

    for child in &node.children {
        let child_size = measure_intrinsic(child, inner_avail);
        let child_w = child_size.width + child.style.margin.horizontal();
        let child_h = child_size.height + child.style.margin.vertical();
        match node.style.direction {
            FlexDirection::Row => {
                main_sum += child_w;
                cross_max = cross_max.max(child_h);
            }
            FlexDirection::Column => {
                main_sum += child_h;
                cross_max = cross_max.max(child_w);
            }
        }
    }

    if child_count > 1 {
        main_sum += node.style.gap * (child_count as f32 - 1.0);
    }

    let (content_w, content_h) = match node.style.direction {
        FlexDirection::Row => (main_sum, cross_max),
        FlexDirection::Column => (cross_max, main_sum),
    };

    let auto_w = (content_w + node.style.padding.horizontal()).max(node.intrinsic_size.width);
    let auto_h = (content_h + node.style.padding.vertical()).max(node.intrinsic_size.height);

    let w = match node.style.width {
        Dimension::Auto => auto_w,
        dim => dim.resolve(available.width, auto_w),
    };
    let h = match node.style.height {
        Dimension::Auto => auto_h,
        dim => dim.resolve(available.height, auto_h),
    };

    Size::new(w.max(node.style.min_width), h.max(node.style.min_height))
}

fn layout_node(node: &LayoutNode, bounds: Rect, result: &mut LayoutResult) {
    result.rects.insert(node.id, bounds);
    if node.children.is_empty() {
        return;
    }

    let inner_x = bounds.x + node.style.padding.left;
    let inner_y = bounds.y + node.style.padding.top;
    let inner_w = (bounds.width - node.style.padding.horizontal()).max(0.0);
    let inner_h = (bounds.height - node.style.padding.vertical()).max(0.0);
    let inner_avail = Size::new(inner_w, inner_h);

    let is_row = node.style.direction == FlexDirection::Row;
    let main_avail = if is_row { inner_w } else { inner_h };
    let cross_avail = if is_row { inner_h } else { inner_w };
    let n = node.children.len();
    let total_gap = if n > 1 {
        node.style.gap * (n as f32 - 1.0)
    } else {
        0.0
    };

    struct ChildMeasure {
        base_main: f32,
        base_cross: f32,
        main_margin_start: f32,
        main_margin_end: f32,
        cross_margin_start: f32,
        cross_margin_end: f32,
        cross_is_auto: bool,
    }

    let mut measures = Vec::with_capacity(n);
    let mut used_main = total_gap;
    let mut total_grow = 0.0_f32;
    let mut total_shrink = 0.0_f32;

    for child in &node.children {
        let intrinsic = measure_intrinsic(child, inner_avail);
        let (base_main, base_cross, m_start, m_end, c_start, c_end, cross_is_auto) = if is_row {
            (
                intrinsic.width,
                intrinsic.height,
                child.style.margin.left,
                child.style.margin.right,
                child.style.margin.top,
                child.style.margin.bottom,
                child.style.height == Dimension::Auto,
            )
        } else {
            (
                intrinsic.height,
                intrinsic.width,
                child.style.margin.top,
                child.style.margin.bottom,
                child.style.margin.left,
                child.style.margin.right,
                child.style.width == Dimension::Auto,
            )
        };
        used_main += base_main + m_start + m_end;
        total_grow += child.style.flex_grow.max(0.0);
        total_shrink += child.style.flex_shrink.max(0.0);
        measures.push(ChildMeasure {
            base_main,
            base_cross,
            main_margin_start: m_start,
            main_margin_end: m_end,
            cross_margin_start: c_start,
            cross_margin_end: c_end,
            cross_is_auto,
        });
    }

    let free_space = main_avail - used_main;
    let mut resolved_main: Vec<f32> = measures.iter().map(|m| m.base_main).collect();
    if free_space > 0.0 && total_grow > 0.0 {
        for (idx, m) in measures.iter().enumerate() {
            let grow = node.children[idx].style.flex_grow.max(0.0);
            if grow > 0.0 {
                resolved_main[idx] = m.base_main + free_space * (grow / total_grow);
            }
        }
    } else if free_space < 0.0 && total_shrink > 0.0 {
        // Standard Flexbox proportional shrink (flex_shrink * base_main) with freeze-and-redistribute.
        let min_mains: Vec<f32> = (0..n)
            .map(|idx| {
                let c = &node.children[idx];
                (if is_row {
                    c.style.min_width
                } else {
                    c.style.min_height
                })
                .max(0.0)
            })
            .collect();
        let mut frozen = vec![false; n];
        for idx in 0..n {
            let shrink = node.children[idx].style.flex_shrink.max(0.0);
            if shrink == 0.0 || measures[idx].base_main <= min_mains[idx] {
                resolved_main[idx] = measures[idx].base_main.max(min_mains[idx]);
                frozen[idx] = true;
            }
        }
        loop {
            let used_frozen: f32 = (0..n)
                .filter(|&i| frozen[i])
                .map(|i| {
                    resolved_main[i] + measures[i].main_margin_start + measures[i].main_margin_end
                })
                .sum();
            let base_unfrozen: f32 = (0..n)
                .filter(|&i| !frozen[i])
                .map(|i| {
                    measures[i].base_main
                        + measures[i].main_margin_start
                        + measures[i].main_margin_end
                })
                .sum();
            let deficit = (used_frozen + base_unfrozen + total_gap) - main_avail;
            if deficit <= 0.0 {
                break;
            }
            let scaled_sum: f32 = (0..n)
                .filter(|&i| !frozen[i])
                .map(|i| node.children[i].style.flex_shrink.max(0.0) * measures[i].base_main)
                .sum();
            if scaled_sum <= 1e-6 {
                break;
            }
            let mut clamped_any = false;
            for i in 0..n {
                if !frozen[i] {
                    let weight =
                        node.children[i].style.flex_shrink.max(0.0) * measures[i].base_main;
                    let candidate = measures[i].base_main - deficit * (weight / scaled_sum);
                    if candidate <= min_mains[i] {
                        resolved_main[i] = min_mains[i];
                        frozen[i] = true;
                        clamped_any = true;
                    } else {
                        resolved_main[i] = candidate;
                    }
                }
            }
            if !clamped_any {
                break;
            }
        }
    }
    for size in &mut resolved_main {
        *size = size.max(0.0);
    }

    let occupied_without_justify: f32 = resolved_main
        .iter()
        .zip(measures.iter())
        .map(|(sz, m)| sz + m.main_margin_start + m.main_margin_end)
        .sum::<f32>()
        + total_gap;
    let remaining = (main_avail - occupied_without_justify).max(0.0);

    let (mut cursor_main, extra_gap) = match node.style.justify_content {
        JustifyContent::Start => (0.0, 0.0),
        JustifyContent::Center => (remaining * 0.5, 0.0),
        JustifyContent::End => (remaining, 0.0),
        JustifyContent::SpaceBetween => {
            if n > 1 {
                (0.0, remaining / (n as f32 - 1.0))
            } else {
                (0.0, 0.0)
            }
        }
        JustifyContent::SpaceAround => {
            let step = remaining / n as f32;
            (step * 0.5, step)
        }
    };

    for idx in 0..n {
        let child = &node.children[idx];
        let m = &measures[idx];
        let main_len = resolved_main[idx];
        let cross_avail_for_child =
            (cross_avail - m.cross_margin_start - m.cross_margin_end).max(0.0);

        let cross_len = if node.style.align_items == AlignItems::Stretch && m.cross_is_auto {
            cross_avail_for_child
        } else {
            m.base_cross.min(cross_avail_for_child)
        };

        let cross_offset = match node.style.align_items {
            AlignItems::Start | AlignItems::Stretch => m.cross_margin_start,
            AlignItems::Center => {
                m.cross_margin_start + (cross_avail_for_child - cross_len).max(0.0) * 0.5
            }
            AlignItems::End => m.cross_margin_start + (cross_avail_for_child - cross_len).max(0.0),
        };

        let main_pos = cursor_main + m.main_margin_start;
        let child_rect = if is_row {
            Rect::new(
                inner_x + main_pos,
                inner_y + cross_offset,
                main_len,
                cross_len,
            )
        } else {
            Rect::new(
                inner_x + cross_offset,
                inner_y + main_pos,
                cross_len,
                main_len,
            )
        };

        layout_node(child, child_rect, result);
        cursor_main +=
            m.main_margin_start + main_len + m.main_margin_end + node.style.gap + extra_gap;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use amaterasu_core::Edges;

    #[test]
    fn vstack_with_padding_gap_and_flex_grow() {
        let root = LayoutNode::new(
            1,
            LayoutStyle {
                direction: FlexDirection::Column,
                padding: Edges::all(16.0),
                gap: 8.0,
                ..Default::default()
            },
            Size::ZERO,
        )
        .with_children(vec![
            LayoutNode::new(
                2,
                LayoutStyle {
                    height: Dimension::Px(40.0),
                    ..Default::default()
                },
                Size::new(100.0, 40.0),
            ),
            LayoutNode::new(
                3,
                LayoutStyle {
                    flex_grow: 1.0,
                    ..Default::default()
                },
                Size::new(100.0, 20.0),
            ),
            LayoutNode::new(
                4,
                LayoutStyle {
                    height: Dimension::Px(32.0),
                    ..Default::default()
                },
                Size::new(100.0, 32.0),
            ),
        ]);

        let res = compute_layout(&root, Size::new(400.0, 300.0));
        // Inner width = 400 - 32 = 368; inner height = 300 - 32 = 268.
        // Gaps = 8 * 2 = 16; fixed heights = 40 + 32 = 72; flex_grow child = 268 - 16 - 72 = 180.
        assert_eq!(res.rect(2), Some(Rect::new(16.0, 16.0, 368.0, 40.0)));
        assert_eq!(res.rect(3), Some(Rect::new(16.0, 64.0, 368.0, 180.0)));
        assert_eq!(res.rect(4), Some(Rect::new(16.0, 252.0, 368.0, 32.0)));

        let dpi_150 = DpiScale::from_dpi(144);
        assert_eq!(
            res.physical_rect(2, dpi_150),
            Some(PhysicalRect {
                x: 24,
                y: 24,
                width: 552,
                height: 60
            })
        );
    }

    #[test]
    fn hstack_space_between_and_nested_row() {
        let root = LayoutNode::new(
            10,
            LayoutStyle {
                direction: FlexDirection::Row,
                justify_content: JustifyContent::SpaceBetween,
                align_items: AlignItems::Center,
                padding: Edges::symmetric(20.0, 10.0),
                ..Default::default()
            },
            Size::ZERO,
        )
        .with_children(vec![
            LayoutNode::new(
                11,
                LayoutStyle {
                    width: Dimension::Px(80.0),
                    height: Dimension::Px(30.0),
                    ..Default::default()
                },
                Size::ZERO,
            ),
            LayoutNode::new(
                12,
                LayoutStyle {
                    width: Dimension::Px(100.0),
                    height: Dimension::Px(40.0),
                    ..Default::default()
                },
                Size::ZERO,
            ),
        ]);

        let res = compute_layout(&root, Size::new(300.0, 100.0));
        // Inner width = 260, inner height = 80.
        // Child 11: x=20, y=10 + (80-30)/2 = 35, w=80, h=30
        // Child 12: x=20 + 260 - 100 = 180, y=10 + (80-40)/2 = 30, w=100, h=40
        assert_eq!(res.rect(11), Some(Rect::new(20.0, 35.0, 80.0, 30.0)));
        assert_eq!(res.rect(12), Some(Rect::new(180.0, 30.0, 100.0, 40.0)));
    }

    #[test]
    fn proportional_shrink_respects_zero_shrink_and_freezes_clamped_children() {
        let root = LayoutNode::new(
            20,
            LayoutStyle {
                direction: FlexDirection::Column,
                gap: 8.0,
                ..Default::default()
            },
            Size::ZERO,
        )
        .with_children(vec![
            LayoutNode::new(
                21,
                LayoutStyle {
                    height: Dimension::Px(34.0),
                    min_height: 34.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                Size::new(100.0, 34.0),
            ),
            LayoutNode::new(
                22,
                LayoutStyle {
                    height: Dimension::Px(1.0),
                    min_height: 1.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                Size::new(1.0, 1.0),
            ),
            LayoutNode::new(
                23,
                LayoutStyle {
                    min_height: 60.0,
                    flex_grow: 1.0,
                    flex_shrink: 1.0,
                    ..Default::default()
                },
                Size::new(100.0, 240.0),
            ),
            LayoutNode::new(
                24,
                LayoutStyle {
                    height: Dimension::Px(34.0),
                    min_height: 34.0,
                    flex_shrink: 0.0,
                    ..Default::default()
                },
                Size::new(100.0, 34.0),
            ),
        ]);

        // Available height = 200; gaps = 24; fixed children = 34 + 1 + 34 = 69 -> list gets 107.
        let res = compute_layout(&root, Size::new(300.0, 200.0));
        assert_eq!(res.rect(21), Some(Rect::new(0.0, 0.0, 300.0, 34.0)));
        assert_eq!(res.rect(22), Some(Rect::new(0.0, 42.0, 300.0, 1.0)));
        assert_eq!(res.rect(23), Some(Rect::new(0.0, 51.0, 300.0, 107.0)));
        assert_eq!(res.rect(24), Some(Rect::new(0.0, 166.0, 300.0, 34.0)));
    }
}
