use crate::geometry::DpiScale;

/// Application theme preference.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ThemeMode {
    /// Follow the Windows OS light/dark preference dynamically.
    #[default]
    System,
    Light,
    Dark,
}

/// Resolved Windows OS theme polarity.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum SystemTheme {
    #[default]
    Light,
    Dark,
}

impl ThemeMode {
    /// Resolves the effective theme given the OS system theme.
    pub fn resolve(self, system: SystemTheme) -> SystemTheme {
        match self {
            ThemeMode::System => system,
            ThemeMode::Light => SystemTheme::Light,
            ThemeMode::Dark => SystemTheme::Dark,
        }
    }
}

/// Windows 11 DWM backdrop material (`DWMWA_SYSTEMBACKDROP_TYPE`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Backdrop {
    #[default]
    None,
    /// Windows 11 Mica material (`DWMSBT_MAINWINDOW = 2`).
    Mica,
    /// Windows 11 Tabbed / Alt Mica material (`DWMSBT_TABBEDWINDOW = 4`).
    MicaAlt,
    /// Windows 11 Acrylic translucent blur (`DWMSBT_TRANSIENTWINDOW = 3`).
    Acrylic,
}

impl Backdrop {
    /// Returns the numeric `DWM_SYSTEMBACKDROP_TYPE` value used by `DwmSetWindowAttribute`.
    pub fn dwm_backdrop_type(self) -> u32 {
        match self {
            Backdrop::None => 1,
            Backdrop::Mica => 2,
            Backdrop::Acrylic => 3,
            Backdrop::MicaAlt => 4,
        }
    }
}

/// Corner curvature style for widgets and surface containers.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum CornerStyle {
    #[default]
    Sharp,
    /// Rounded corners with the given radius in device-independent pixels (DIP).
    Rounded(u16),
    /// Capsule / stadium shape whose radius equals half of the shorter edge.
    Pill,
    /// True circle shape (`radius = min(width, height) / 2`).
    Circle,
}

impl CornerStyle {
    /// Computes the corner radius in physical pixels for a control of size `(width_px, height_px)`.
    pub fn resolve_radius_px(self, width_px: f32, height_px: f32, dpi: DpiScale) -> f32 {
        let max_radius = (width_px.min(height_px) * 0.5).max(0.0);
        match self {
            CornerStyle::Sharp => 0.0,
            CornerStyle::Rounded(dip) => (dip as f32 * dpi.scale_factor()).clamp(0.0, max_radius),
            CornerStyle::Pill | CornerStyle::Circle => max_radius,
        }
    }
}

/// Semantic visual variant for buttons and surface controls.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum VisualVariant {
    #[default]
    Standard,
    Accent,
    Subtle,
    Outline,
}

/// Interactive state of a control used when resolving colors.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum ControlState {
    #[default]
    Normal,
    Hovered,
    Pressed,
    Disabled,
}

/// Resolved fill, border, and text colors for a specific control variant and state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ControlPalette {
    pub fill: Color,
    pub border: Color,
    pub text: Color,
    pub border_width_dip: f32,
}

/// RGBA color representation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Color {
    pub r: u8,
    pub g: u8,
    pub b: u8,
    pub a: u8,
}

impl Color {
    pub const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Self {
        Self { r, g, b, a }
    }

    pub const fn rgb(r: u8, g: u8, b: u8) -> Self {
        Self { r, g, b, a: 255 }
    }

    /// Returns a copy of this color with a replaced alpha channel.
    pub const fn with_alpha(self, a: u8) -> Self {
        Self { a, ..self }
    }

    /// Encodes as Win32 `COLORREF` (`0x00BBGGRR`).
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
    }

    /// Encodes as 32bpp little-endian `BGRA` pixel (`0xAARRGGBB` in `u32`).
    pub const fn to_bgra_u32(self) -> u32 {
        (self.b as u32) | ((self.g as u32) << 8) | ((self.r as u32) << 16) | ((self.a as u32) << 24)
    }

    /// Alpha-composites `self` (foreground) over `dst` (background).
    pub fn blend_over(self, dst: Color) -> Color {
        if self.a == 255 {
            return self;
        }
        if self.a == 0 {
            return dst;
        }
        let src_a = self.a as f32 / 255.0;
        let dst_a = dst.a as f32 / 255.0;
        let out_a = src_a + dst_a * (1.0 - src_a);
        if out_a <= 0.0 {
            return Color::rgba(0, 0, 0, 0);
        }
        let blend = |s: u8, d: u8| -> u8 {
            let num = (s as f32 * src_a) + (d as f32 * dst_a * (1.0 - src_a));
            (num / out_a).round().clamp(0.0, 255.0) as u8
        };
        Color {
            r: blend(self.r, dst.r),
            g: blend(self.g, dst.g),
            b: blend(self.b, dst.b),
            a: (out_a * 255.0).round().clamp(0.0, 255.0) as u8,
        }
    }
}

/// Windows 11 Fluent Design semantic color tokens.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct FluentTokens {
    pub theme: SystemTheme,
    pub background: Color,
    pub surface: Color,
    pub accent: Color,
    pub text_primary: Color,
    pub text_secondary: Color,
    pub border: Color,
    pub focus_ring: Color,
    pub surface_hover: Color,
    pub surface_pressed: Color,
    pub accent_hover: Color,
    pub accent_pressed: Color,
    pub text_on_accent: Color,
    pub subtle_hover: Color,
    pub subtle_pressed: Color,
    pub disabled_bg: Color,
    pub disabled_text: Color,
}

impl FluentTokens {
    /// Returns the standard Windows 11 Fluent palette for the resolved theme.
    pub const fn for_theme(theme: SystemTheme) -> Self {
        match theme {
            SystemTheme::Light => Self {
                theme: SystemTheme::Light,
                background: Color::rgb(243, 243, 243),
                surface: Color::rgb(255, 255, 255),
                accent: Color::rgb(0, 103, 192),
                text_primary: Color::rgb(27, 27, 27),
                text_secondary: Color::rgb(92, 92, 92),
                border: Color::rgba(0, 0, 0, 20),
                focus_ring: Color::rgb(0, 95, 184),
                surface_hover: Color::rgb(249, 249, 249),
                surface_pressed: Color::rgb(240, 240, 240),
                accent_hover: Color::rgb(25, 117, 197),
                accent_pressed: Color::rgb(0, 88, 165),
                text_on_accent: Color::rgb(255, 255, 255),
                subtle_hover: Color::rgba(0, 0, 0, 10),
                subtle_pressed: Color::rgba(0, 0, 0, 18),
                disabled_bg: Color::rgba(0, 0, 0, 12),
                disabled_text: Color::rgb(156, 156, 156),
            },
            SystemTheme::Dark => Self {
                theme: SystemTheme::Dark,
                background: Color::rgb(32, 32, 32),
                surface: Color::rgb(43, 43, 43),
                accent: Color::rgb(96, 205, 255),
                text_primary: Color::rgb(255, 255, 255),
                text_secondary: Color::rgb(200, 200, 200),
                border: Color::rgba(255, 255, 255, 22),
                focus_ring: Color::rgb(153, 235, 255),
                surface_hover: Color::rgb(54, 54, 54),
                surface_pressed: Color::rgb(38, 38, 38),
                accent_hover: Color::rgb(115, 211, 255),
                accent_pressed: Color::rgb(77, 186, 236),
                text_on_accent: Color::rgb(18, 24, 30),
                subtle_hover: Color::rgba(255, 255, 255, 15),
                subtle_pressed: Color::rgba(255, 255, 255, 24),
                disabled_bg: Color::rgba(255, 255, 255, 11),
                disabled_text: Color::rgb(122, 122, 122),
            },
        }
    }

    /// Resolves fill, border, and text colors for the requested variant and state.
    pub fn resolve_palette(&self, variant: VisualVariant, state: ControlState) -> ControlPalette {
        if state == ControlState::Disabled {
            return ControlPalette {
                fill: match variant {
                    VisualVariant::Subtle | VisualVariant::Outline => Color::rgba(0, 0, 0, 0),
                    VisualVariant::Standard | VisualVariant::Accent => self.disabled_bg,
                },
                border: match variant {
                    VisualVariant::Outline => self.border,
                    _ => Color::rgba(0, 0, 0, 0),
                },
                text: self.disabled_text,
                border_width_dip: if variant == VisualVariant::Outline {
                    1.0
                } else {
                    0.0
                },
            };
        }

        match variant {
            VisualVariant::Standard => ControlPalette {
                fill: match state {
                    ControlState::Normal => self.surface,
                    ControlState::Hovered => self.surface_hover,
                    ControlState::Pressed => self.surface_pressed,
                    ControlState::Disabled => self.disabled_bg,
                },
                border: match self.theme {
                    SystemTheme::Light => Color::rgba(0, 0, 0, 36),
                    SystemTheme::Dark => Color::rgba(255, 255, 255, 36),
                },
                text: self.text_primary,
                border_width_dip: 1.0,
            },
            VisualVariant::Accent => ControlPalette {
                fill: match state {
                    ControlState::Normal => self.accent,
                    ControlState::Hovered => self.accent_hover,
                    ControlState::Pressed => self.accent_pressed,
                    ControlState::Disabled => self.disabled_bg,
                },
                border: Color::rgba(0, 0, 0, 0),
                text: self.text_on_accent,
                border_width_dip: 0.0,
            },
            VisualVariant::Subtle => ControlPalette {
                fill: match state {
                    ControlState::Normal => Color::rgba(0, 0, 0, 0),
                    ControlState::Hovered => self.subtle_hover,
                    ControlState::Pressed => self.subtle_pressed,
                    ControlState::Disabled => Color::rgba(0, 0, 0, 0),
                },
                border: Color::rgba(0, 0, 0, 0),
                text: self.text_primary,
                border_width_dip: 0.0,
            },
            VisualVariant::Outline => ControlPalette {
                fill: match state {
                    ControlState::Normal => Color::rgba(0, 0, 0, 0),
                    ControlState::Hovered => self.subtle_hover,
                    ControlState::Pressed => self.subtle_pressed,
                    ControlState::Disabled => Color::rgba(0, 0, 0, 0),
                },
                border: match self.theme {
                    SystemTheme::Light => Color::rgba(0, 0, 0, 72),
                    SystemTheme::Dark => Color::rgba(255, 255, 255, 72),
                },
                text: self.text_primary,
                border_width_dip: 1.0,
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn theme_mode_and_tokens() {
        assert_eq!(
            ThemeMode::System.resolve(SystemTheme::Dark),
            SystemTheme::Dark
        );
        assert_eq!(
            ThemeMode::Light.resolve(SystemTheme::Dark),
            SystemTheme::Light
        );
        assert_eq!(
            ThemeMode::Dark.resolve(SystemTheme::Light),
            SystemTheme::Dark
        );

        let light = FluentTokens::for_theme(SystemTheme::Light);
        let dark = FluentTokens::for_theme(SystemTheme::Dark);
        assert_ne!(light.background, dark.background);
        assert_eq!(Backdrop::Mica.dwm_backdrop_type(), 2);
        assert_eq!(Backdrop::Acrylic.dwm_backdrop_type(), 3);
        assert_eq!(Backdrop::MicaAlt.dwm_backdrop_type(), 4);
    }

    #[test]
    fn corner_radius_and_palette_resolution() {
        let dpi_150 = DpiScale::from_dpi(144);
        assert_eq!(
            CornerStyle::Sharp.resolve_radius_px(120.0, 40.0, dpi_150),
            0.0
        );
        assert_eq!(
            CornerStyle::Rounded(8).resolve_radius_px(120.0, 40.0, dpi_150),
            12.0
        );
        assert_eq!(
            CornerStyle::Pill.resolve_radius_px(120.0, 40.0, dpi_150),
            20.0
        );
        assert_eq!(
            CornerStyle::Circle.resolve_radius_px(40.0, 40.0, dpi_150),
            20.0
        );

        let light = FluentTokens::for_theme(SystemTheme::Light);
        let dark = FluentTokens::for_theme(SystemTheme::Dark);
        let light_accent = light.resolve_palette(VisualVariant::Accent, ControlState::Normal);
        let dark_accent = dark.resolve_palette(VisualVariant::Accent, ControlState::Normal);
        assert_eq!(light_accent.text, Color::rgb(255, 255, 255));
        assert!(dark_accent.text.r < 64 && dark_accent.text.g < 64 && dark_accent.text.b < 64);

        let bg = Color::rgb(32, 32, 32);
        let overlay = Color::rgba(255, 255, 255, 128);
        let blended = overlay.blend_over(bg);
        assert!(blended.r > 100 && blended.r < 180);
        assert_eq!(blended.a, 255);
    }
}
