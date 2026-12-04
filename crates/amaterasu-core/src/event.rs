use crate::geometry::Size;
use crate::theme::{Backdrop, SystemTheme, ThemeMode};

/// Events emitted by the platform backend and consumed by the application loop.
#[derive(Debug, Clone, PartialEq)]
pub enum UiEvent {
    Click { target: u64 },
    TextChanged { target: u64, text: String },
    CheckedChanged { target: u64, checked: bool },
    ListSelected { target: u64, index: usize },
    SplitterDragged { target: u64, delta_dip: f32 },
    SplitterDragEnded { target: u64 },
    WindowResized { width: f32, height: f32 },
    DpiChanged { dpi: u32 },
    SystemThemeChanged { theme: SystemTheme },
    HotkeyPressed { id: u32 },
    TrayMenuSelected { id: u32 },
    CloseRequested,
}

/// Modifier keys for global Windows hotkeys (`RegisterHotKey`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct Modifiers(u32);

impl Modifiers {
    pub const NONE: Self = Self(0);
    pub const ALT: Self = Self(0x0001);
    pub const CTRL: Self = Self(0x0002);
    pub const SHIFT: Self = Self(0x0004);
    pub const WIN: Self = Self(0x0008);

    pub const fn bits(self) -> u32 {
        self.0
    }

    pub const fn contains(self, other: Self) -> bool {
        (self.0 & other.0) == other.0
    }

    pub const fn union(self, other: Self) -> Self {
        Self(self.0 | other.0)
    }
}

impl std::ops::BitOr for Modifiers {
    type Output = Self;

    fn bitor(self, rhs: Self) -> Self::Output {
        self.union(rhs)
    }
}

/// Global system-wide hotkey specification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct HotkeySpec {
    pub id: u32,
    pub modifiers: Modifiers,
    pub key: char,
}

impl HotkeySpec {
    pub fn new(id: u32, modifiers: Modifiers, key: char) -> Self {
        Self {
            id,
            modifiers,
            key: key.to_ascii_uppercase(),
        }
    }
}

/// Menu item inside a Windows notification area (system tray) context menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayMenuItem {
    pub id: u32,
    pub label: String,
    pub enabled: bool,
}

impl TrayMenuItem {
    pub fn new(id: u32, label: impl Into<String>) -> Self {
        Self {
            id,
            label: label.into(),
            enabled: true,
        }
    }

    pub fn disabled(mut self) -> Self {
        self.enabled = false;
        self
    }
}

/// System tray icon specification (`Shell_NotifyIconW`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayIconSpec {
    pub tooltip: String,
    pub menu: Vec<TrayMenuItem>,
}

impl TrayIconSpec {
    pub fn new(tooltip: impl Into<String>) -> Self {
        Self {
            tooltip: tooltip.into(),
            menu: Vec::new(),
        }
    }

    pub fn with_menu(mut self, menu: Vec<TrayMenuItem>) -> Self {
        self.menu = menu;
        self
    }
}

/// Top-level native window configuration.
#[derive(Debug, Clone, PartialEq)]
pub struct WindowSpec {
    pub title: String,
    pub width: f32,
    pub height: f32,
    pub min_size: Option<Size>,
    pub backdrop: Backdrop,
    pub theme_mode: ThemeMode,
    pub resizable: bool,
}

impl Default for WindowSpec {
    fn default() -> Self {
        Self {
            title: String::from("Amaterasu App"),
            width: 800.0,
            height: 600.0,
            min_size: None,
            backdrop: Backdrop::Mica,
            theme_mode: ThemeMode::System,
            resizable: true,
        }
    }
}

impl WindowSpec {
    pub fn new(title: impl Into<String>, width: f32, height: f32) -> Self {
        Self {
            title: title.into(),
            width,
            height,
            ..Default::default()
        }
    }
}
