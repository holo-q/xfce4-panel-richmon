//! Configuration management with serde JSON
//!
//! Stores plugin configuration as JSON. Supports multiple monitor items
//! with different data sources (commands, file polling, sockets).

use serde::{Deserialize, Serialize};
use std::path::PathBuf;
use anyhow::Result;

/// Plugin configuration
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    /// Monitor items (multiple commands/sources in one plugin)
    pub items: Vec<MonitorItem>,

    /// Whether to show a label
    pub use_label: bool,

    /// Label text
    pub label: String,

    /// Font (Pango font description)
    pub font: Option<String>,

    /// Force single row layout
    pub single_row: bool,
}

/// A single monitor item with its data source
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct MonitorItem {
    /// Unique identifier for this item
    pub id: String,

    /// Data source configuration
    pub source: DataSource,

    /// Optional display format override
    pub format: Option<String>,
}

/// How to get data for a monitor item
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum DataSource {
    /// Run a command on an interval (richmon manages the timing)
    Command {
        command: String,
        #[serde(default = "default_interval")]
        interval_ms: u32,
    },

    /// Poll a file for changes (external process writes to it)
    /// Richmon watches with inotify and reads on change
    File {
        path: String,
        #[serde(default = "default_debounce")]
        debounce_ms: u32,
    },

    /// Read from a Unix socket (external process sends data)
    Socket {
        path: String,
    },

    /// Read from a named pipe/FIFO
    Fifo {
        path: String,
    },

    /// Subscribe to D-Bus signal
    Dbus {
        #[serde(default = "default_bus")]
        bus: String,
        path: String,
        interface: String,
        signal: String,
    },

    /// Post monitor - event-driven blinker
    ///
    /// Static label/icon that blinks on signal. For notification-style indicators.
    /// Signal via FIFO: echo "#ff0000" > /tmp/richmon-post-<channel>
    /// Or just: echo "" > /tmp/richmon-post-<channel> (uses default_color)
    ///
    /// Gamedev juice: rapid successive signals show as distinct blinks via
    /// brief off-buffer state between blinks.
    Post {
        /// Channel name (FIFO created at /tmp/richmon-post-<channel>)
        channel: String,
        /// Static label text (pango markup supported)
        label: String,
        /// Optional icon name
        #[serde(default)]
        icon: Option<String>,
        /// Default blink color (when signal doesn't specify)
        #[serde(default = "default_post_color")]
        default_color: String,
        /// Idle/dim color
        #[serde(default = "default_idle_color")]
        idle_color: String,
        /// Blink on duration in ms
        #[serde(default = "default_blink_on")]
        blink_on_ms: u32,
        /// Blink off buffer duration in ms (for double-tap juice)
        #[serde(default = "default_blink_off")]
        blink_off_ms: u32,
    },
}

fn default_interval() -> u32 { 30000 }
fn default_post_color() -> String { "#e92020".to_string() }
fn default_idle_color() -> String { "#666666".to_string() }
fn default_blink_on() -> u32 { 450 }
fn default_blink_off() -> u32 { 75 }
fn default_debounce() -> u32 { 100 }
fn default_bus() -> String { "session".to_string() }

impl Default for Config {
    fn default() -> Self {
        Config {
            items: vec![],
            use_label: false,
            label: String::new(),
            font: None,
            single_row: true,
        }
    }
}

impl Config {
    /// Load config from JSON file
    pub fn load(path: &PathBuf) -> Result<Self> {
        if path.exists() {
            let content = std::fs::read_to_string(path)?;
            let config: Config = serde_json::from_str(&content)?;
            Ok(config)
        } else {
            Ok(Config::default())
        }
    }

    /// Save config to JSON file
    pub fn save(&self, path: &PathBuf) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }

    /// Import from genmon xfconf settings (single command → single item)
    pub fn import_from_genmon(plugin_id: &str) -> Result<Self> {
        use std::process::Command;

        let mut config = Config::default();
        let base = format!("/plugins/{}", plugin_id);

        // Command
        let mut command = String::new();
        let mut interval_ms = 30000u32;

        if let Ok(output) = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &format!("{}/command", base)])
            .output()
        {
            if output.status.success() {
                command = String::from_utf8_lossy(&output.stdout).trim().to_string();
            }
        }

        if let Ok(output) = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &format!("{}/update-period", base)])
            .output()
        {
            if output.status.success() {
                if let Ok(period) = String::from_utf8_lossy(&output.stdout).trim().parse() {
                    interval_ms = period;
                }
            }
        }

        if !command.is_empty() {
            config.items.push(MonitorItem {
                id: "imported".to_string(),
                source: DataSource::Command { command, interval_ms },
                format: None,
            });
        }

        // Label
        if let Ok(output) = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &format!("{}/text", base)])
            .output()
        {
            if output.status.success() {
                config.label = String::from_utf8_lossy(&output.stdout).trim().to_string();
            }
        }

        if let Ok(output) = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &format!("{}/use-label", base)])
            .output()
        {
            if output.status.success() {
                let val = String::from_utf8_lossy(&output.stdout).trim().to_lowercase();
                config.use_label = val == "true" || val == "1";
            }
        }

        if let Ok(output) = Command::new("xfconf-query")
            .args(["-c", "xfce4-panel", "-p", &format!("{}/font", base)])
            .output()
        {
            if output.status.success() {
                let font = String::from_utf8_lossy(&output.stdout).trim().to_string();
                if !font.is_empty() {
                    config.font = Some(font);
                }
            }
        }

        Ok(config)
    }
}
