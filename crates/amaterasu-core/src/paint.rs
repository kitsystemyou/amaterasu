use crate::theme::Color;

/// Parameters for rasterizing an anti-aliased rounded rectangle, pill, or circle.
#[derive(Debug, Clone, Copy)]
pub struct RoundedShapeSpec {
    pub width: usize,
    pub height: usize,
    pub backdrop: Color,
    pub fill: Color,
    pub border_color: Color,
    pub corner_radius_px: f32,
    pub border_width_px: f32,
    pub is_circle: bool,
    pub focus_ring: Option<Color>,
}

/// Rasterizes an anti-aliased rounded shape into `out_bgra` (`width * height` pixels in `0xAARRGGBB` BGRA).
///
/// Evaluates a Signed Distance Field (SDF) at each pixel center so curved corners,
/// pill endcaps, and circles render smoothly without GDI jagged edges.
pub fn rasterize_rounded_shape(spec: &RoundedShapeSpec, out_bgra: &mut [u32]) {
    if spec.width == 0 || spec.height == 0 {
        return;
    }
    let expected = spec.width.saturating_mul(spec.height);
    if out_bgra.len() < expected {
        return;
    }

    let w = spec.width as f32;
    let h = spec.height as f32;
    let cx = w * 0.5;
    let cy = h * 0.5;
    let inset = if spec.focus_ring.is_some() { 1.5 } else { 0.5 };
    let half_w = (cx - inset).max(0.5);
    let half_h = (cy - inset).max(0.5);
    let radius = if spec.is_circle {
        half_w.min(half_h)
    } else {
        spec.corner_radius_px.clamp(0.0, half_w.min(half_h))
    };
    let border_w = spec.border_width_px.max(0.0);

    for y in 0..spec.height {
        let py = y as f32 + 0.5 - cy;
        let row_offset = y * spec.width;
        for x in 0..spec.width {
            let px = x as f32 + 0.5 - cx;
            let dist = if spec.is_circle {
                px.hypot(py) - radius
            } else {
                rounded_box_sdf(px, py, half_w, half_h, radius)
            };

            let outer_cov = (0.5 - dist).clamp(0.0, 1.0);
            let mut pixel = spec.backdrop;

            if outer_cov > 0.0 {
                let inner_cov = if border_w > 0.0 {
                    (0.5 - (dist + border_w)).clamp(0.0, 1.0)
                } else {
                    outer_cov
                };
                let border_cov = (outer_cov - inner_cov).max(0.0);

                if inner_cov > 0.0 && spec.fill.a > 0 {
                    let eff_a = ((spec.fill.a as f32) * inner_cov).round().clamp(0.0, 255.0) as u8;
                    pixel = spec.fill.with_alpha(eff_a).blend_over(pixel);
                }
                if border_cov > 0.0 && spec.border_color.a > 0 {
                    let eff_a = ((spec.border_color.a as f32) * border_cov)
                        .round()
                        .clamp(0.0, 255.0) as u8;
                    pixel = spec.border_color.with_alpha(eff_a).blend_over(pixel);
                }
            }

            if let Some(ring_color) = spec.focus_ring {
                let ring_cov = (1.0 - (dist - 0.5).abs() / 1.0).clamp(0.0, 1.0);
                if ring_cov > 0.0 && ring_color.a > 0 {
                    let eff_a = ((ring_color.a as f32) * ring_cov).round().clamp(0.0, 255.0) as u8;
                    pixel = ring_color.with_alpha(eff_a).blend_over(pixel);
                }
            }

            out_bgra[row_offset + x] = pixel.with_alpha(255).to_bgra_u32();
        }
    }
}

#[inline]
fn rounded_box_sdf(px: f32, py: f32, half_w: f32, half_h: f32, radius: f32) -> f32 {
    let qx = px.abs() - (half_w - radius);
    let qy = py.abs() - (half_h - radius);
    let outside = qx.max(0.0).hypot(qy.max(0.0));
    let inside = qx.max(qy).min(0.0);
    outside + inside - radius
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::theme::{ControlState, FluentTokens, SystemTheme, VisualVariant};

    #[test]
    fn pill_and_circle_sdf_rasterization_is_antialiased() {
        let backdrop = Color::rgb(32, 32, 32);
        let fill = Color::rgb(96, 205, 255);
        let border = Color::rgba(255, 255, 255, 80);

        let pill = RoundedShapeSpec {
            width: 80,
            height: 36,
            backdrop,
            fill,
            border_color: border,
            corner_radius_px: 18.0,
            border_width_px: 1.0,
            is_circle: false,
            focus_ring: None,
        };
        let mut buf = vec![0u32; pill.width * pill.height];
        rasterize_rounded_shape(&pill, &mut buf);

        // Top-left corner outside pill should remain pure backdrop.
        assert_eq!(buf[0], backdrop.to_bgra_u32());
        // Center pixel should equal fill.
        assert_eq!(
            buf[(pill.height / 2) * pill.width + (pill.width / 2)],
            fill.to_bgra_u32()
        );

        let circle = RoundedShapeSpec {
            width: 40,
            height: 40,
            backdrop,
            fill,
            border_color: Color::rgba(0, 0, 0, 0),
            corner_radius_px: 20.0,
            border_width_px: 0.0,
            is_circle: true,
            focus_ring: None,
        };
        let mut cbuf = vec![0u32; circle.width * circle.height];
        rasterize_rounded_shape(&circle, &mut cbuf);
        assert_eq!(cbuf[0], backdrop.to_bgra_u32());
        assert_eq!(cbuf[20 * 40 + 20], fill.to_bgra_u32());

        // Check that at least one perimeter pixel is anti-aliased (neither backdrop nor full fill).
        let bg_u32 = backdrop.to_bgra_u32();
        let fill_u32 = fill.to_bgra_u32();
        assert!(cbuf.iter().any(|&p| p != bg_u32 && p != fill_u32));
    }

    #[test]
    fn dark_and_light_accent_text_contrast() {
        let light = FluentTokens::for_theme(SystemTheme::Light)
            .resolve_palette(VisualVariant::Accent, ControlState::Normal);
        let dark = FluentTokens::for_theme(SystemTheme::Dark)
            .resolve_palette(VisualVariant::Accent, ControlState::Normal);
        assert_eq!(light.text, Color::rgb(255, 255, 255));
        assert_ne!(dark.text, Color::rgb(255, 255, 255));
    }
}
