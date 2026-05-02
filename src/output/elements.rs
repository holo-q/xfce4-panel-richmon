//! Parsed element types representing command output

/// A dot to be rendered with cairo (for babel-style indicators)
///
/// When cairo_dots is populated, panel_widget uses DrawingArea instead of labels.
/// This enables ring glow effects and other visual features not possible with Pango.
#[derive(Debug, Clone)]
pub struct CairoDot {
    /// Hex color (e.g., "#f0c040")
    pub color: String,
    /// Ring glow intensity (0.0-1.0) - animated aura during token output
    pub ring_intensity: f64,
    /// Optional hex color for a durable semantic ring such as unread completion
    pub ring_color: Option<String>,
    /// Whether to show outline border
    pub has_outline: bool,
    /// Size multiplier (1.0 = default)
    pub scale: f64,
    /// Workspace for grouping (None = no boundary)
    pub workspace: Option<i32>,
    /// Semantic request to draw this dot inside the highlighted workspace
    /// background. The provider does not choose color or style; richmon does.
    pub highlight_bg: bool,
}

/// Parsed command output
#[derive(Debug, Default, Clone)]
pub struct ParsedOutput {
    /// Text to display (supports Pango markup)
    pub text: Option<String>,
    /// Multiple text items for multi-indicator mode (e.g., manifest-based posts)
    /// Each entry becomes its own label widget, avoiding ink_rect overlap issues
    /// that occur when multiple icons are concatenated into a single label
    pub texts: Vec<String>,
    /// Cairo dots for DrawingArea rendering (babel-style indicators with ring support)
    /// When populated, panel_widget uses DrawingArea instead of labels
    pub cairo_dots: Vec<CairoDot>,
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

/// Menu trigger type - which mouse button opens the menu
#[derive(Debug, Clone, Default, PartialEq)]
pub enum MenuTrigger {
    /// Right-click opens menu (default, traditional context menu)
    #[default]
    Right,
    /// Left-click opens menu (button-style, shows as clickable)
    Left,
}

/// Context menu definition
#[derive(Debug, Clone)]
pub struct MenuDef {
    pub items: Vec<MenuItem>,
    /// Which mouse button triggers the menu (default: right-click)
    pub trigger: MenuTrigger,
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
