/// Accessibility role mapped to Windows UI Automation (UIA) control types.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum A11yRole {
    Window,
    Container,
    Label,
    Button,
    TextInput,
    Checkbox,
    List,
    ListItem,
    Separator,
    Spacer,
}

/// Accessibility metadata attached to a native control.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct A11yProps {
    pub label: Option<String>,
    pub description: Option<String>,
    pub tab_index: Option<i32>,
    pub disabled: bool,
}

impl A11yProps {
    /// Returns true if the control can participate in keyboard tab traversal.
    pub fn is_focusable(&self, role: A11yRole) -> bool {
        if self.disabled {
            return false;
        }
        if self.tab_index.is_some() {
            return true;
        }
        matches!(
            role,
            A11yRole::Button | A11yRole::TextInput | A11yRole::Checkbox | A11yRole::List
        )
    }
}
