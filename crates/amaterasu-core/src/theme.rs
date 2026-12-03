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

    /// Encodes as Win32 `COLORREF` (`0x00BBGGRR`).
    pub const fn to_colorref(self) -> u32 {
        (self.r as u32) | ((self.g as u32) << 8) | ((self.b as u32) << 16)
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
}
