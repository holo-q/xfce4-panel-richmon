//! Parsed element types representing command output

/// Parsed command output
#[derive(Debug, Default, Clone)]
pub struct ParsedOutput {
    /// Text to display (supports Pango markup)
    pub text: Option<String>,
    /// Multiple text items for multi-indicator mode (e.g., manifest-based posts)
    /// Each entry becomes its own label widget, avoiding ink_rect overlap issues
    /// that occur when multiple icons are concatenated into a single label
    pub texts: Vec<String>,
    /// Image file path
    pub image: Option<String>,
    /// Icon name from theme
    pub icon: Option<String>,
    /// Progress bar value (0-100)
    pub bar: Option<u8>,
    /// Tooltip text (supports Pango markup)
    pub tooltip: Option<String>,
    /// CSS styles to apply
    pub css: Option<String>,
    /// Command to run on image click
    pub click_cmd: Option<String>,
    /// Command to run on text click
    pub txtclick_cmd: Option<String>,
    /// Command to run on icon click
    pub iconclick_cmd: Option<String>,
    /// Context menu definition
    pub menu: Option<MenuDef>,
    /// Popover definition
    pub popover: Option<PopoverDef>,
    /// Stream sources for live updates
    pub streams: Vec<StreamDef>,
}

/// Context menu definition
#[derive(Debug, Clone)]
pub struct MenuDef {
    pub items: Vec<MenuItem>,
}

/// Menu item
#[derive(Debug, Clone)]
pub enum MenuItem {
    Action {
        label: String,
        cmd: String,
        icon: Option<String>,
        confirm: Option<String>,
    },
    Separator,
    Submenu {
        label: String,
        items: Vec<MenuItem>,
    },
}

/// Popover definition
#[derive(Debug, Clone)]
pub struct PopoverDef {
    pub delay_ms: u32,
    pub width: Option<i32>,
    pub height: Option<i32>,
    pub content: Vec<PopoverElement>,
}

/// Element that can appear in a popover
#[derive(Debug, Clone)]
pub enum PopoverElement {
    /// Plain text (auto line-wrapped)
    Text(String),
    /// Pango markup text
    Markup(String),
    /// Monospace/preformatted text (for charts, tables, code)
    Mono(String),
    /// Image from file path
    Image(String),
    /// Icon from theme
    Icon(String),
    /// Progress bar (0-100)
    Bar(u8),
    /// Horizontal separator
    Separator,
}

/// Live stream source definition
#[derive(Debug, Clone)]
pub enum StreamDef {
    File {
        path: String,
        debounce_ms: u32,
    },
    Dbus {
        bus: String,
        path: String,
        interface: String,
        signal: String,
    },
    Socket {
        path: String,
    },
    Fifo {
        path: String,
    },
}
