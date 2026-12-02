/// Device-independent pixels (DIP) anchored to 96 DPI.
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, Default)]
pub struct Dip(pub f32);

impl Dip {
    pub const ZERO: Self = Self(0.0);

    pub fn new(value: f32) -> Self {
        Self(value)
    }
}

/// Physical pixels on the target display monitor.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct PhysicalPx(pub i32);

/// Per-Monitor DPI v2 scaling context (Windows standard baseline is 96 DPI = 100%).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct DpiScale {
    dpi: u32,
}

impl Default for DpiScale {
    fn default() -> Self {
        Self::DEFAULT
    }
}

impl DpiScale {
    /// Standard 96 DPI (1.0x scale factor).
    pub const DEFAULT: Self = Self { dpi: 96 };

    /// Creates a DPI scale from a raw dots-per-inch value, clamping invalid values to 96.
    pub fn from_dpi(dpi: u32) -> Self {
        Self {
            dpi: if dpi == 0 { 96 } else { dpi },
        }
    }

    /// Returns the raw DPI value (e.g., 96, 120, 144, 192).
    pub fn dpi(&self) -> u32 {
        self.dpi
    }

    /// Returns the floating-point scale factor relative to 96 DPI.
    pub fn scale_factor(&self) -> f32 {
        self.dpi as f32 / 96.0
    }

    /// Converts device-independent pixels into rounded physical pixels.
    pub fn to_physical(&self, dip: Dip) -> PhysicalPx {
        PhysicalPx((dip.0 * self.scale_factor()).round() as i32)
    }

    /// Converts physical pixels back into device-independent pixels.
    pub fn to_dip(&self, px: PhysicalPx) -> Dip {
        Dip(px.0 as f32 / self.scale_factor())
    }

    /// Converts a logical [`Rect`] in DIPs to a [`PhysicalRect`] in physical pixels.
    pub fn rect_to_physical(&self, rect: Rect) -> PhysicalRect {
        PhysicalRect {
            x: self.to_physical(Dip(rect.x)).0,
            y: self.to_physical(Dip(rect.y)).0,
            width: self.to_physical(Dip(rect.width)).0.max(0),
            height: self.to_physical(Dip(rect.height)).0.max(0),
        }
    }
}

/// 2D point in device-independent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    pub const ZERO: Self = Self { x: 0.0, y: 0.0 };

    pub fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }
}

/// 2D dimensions in device-independent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Size {
    pub width: f32,
    pub height: f32,
}

impl Size {
    pub const ZERO: Self = Self {
        width: 0.0,
        height: 0.0,
    };

    pub fn new(width: f32, height: f32) -> Self {
        Self { width, height }
    }
}

/// Rectangle in device-independent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    pub const ZERO: Self = Self {
        x: 0.0,
        y: 0.0,
        width: 0.0,
        height: 0.0,
    };

    pub fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self {
            x,
            y,
            width,
            height,
        }
    }

    pub fn contains(&self, point: Point) -> bool {
        point.x >= self.x
            && point.x <= self.x + self.width
            && point.y >= self.y
            && point.y <= self.y + self.height
    }
}

/// Rectangle in rounded physical screen pixels.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct PhysicalRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

/// Edge insets (padding or margin) in device-independent pixels.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct Edges {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

impl Edges {
    pub const ZERO: Self = Self {
        top: 0.0,
        right: 0.0,
        bottom: 0.0,
        left: 0.0,
    };

    /// Uniform insets on all four sides.
    pub fn all(value: f32) -> Self {
        Self {
            top: value,
            right: value,
            bottom: value,
            left: value,
        }
    }

    /// Symmetric horizontal and vertical insets.
    pub fn symmetric(horizontal: f32, vertical: f32) -> Self {
        Self {
            top: vertical,
            right: horizontal,
            bottom: vertical,
            left: horizontal,
        }
    }

    pub fn horizontal(&self) -> f32 {
        self.left + self.right
    }

    pub fn vertical(&self) -> f32 {
        self.top + self.bottom
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dpi_scaling_conversions() {
        let scale_100 = DpiScale::from_dpi(96);
        let scale_125 = DpiScale::from_dpi(120);
        let scale_150 = DpiScale::from_dpi(144);
        let scale_200 = DpiScale::from_dpi(192);

        assert_eq!(scale_100.scale_factor(), 1.0);
        assert_eq!(scale_125.to_physical(Dip(100.0)), PhysicalPx(125));
        assert_eq!(scale_150.to_physical(Dip(100.0)), PhysicalPx(150));
        assert_eq!(scale_200.to_physical(Dip(100.0)), PhysicalPx(200));

        let phys_rect = scale_150.rect_to_physical(Rect::new(10.0, 20.0, 200.0, 40.0));
        assert_eq!(
            phys_rect,
            PhysicalRect {
                x: 15,
                y: 30,
                width: 300,
                height: 60
            }
        );

        assert_eq!(DpiScale::from_dpi(0), DpiScale::DEFAULT);
    }
}
