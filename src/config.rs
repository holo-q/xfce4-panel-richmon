//! Configuration management for richmon
//!
//! Architecture:
//! - `MonitorsToml`: Parsed from ~/Workspace/monitors.toml (Spaceship ground truth)
//! - `InstanceConfig`: Per-panel-instance config (which monitors to display)
//! - `Config`: Runtime config built from MonitorsToml + InstanceConfig
//!
//! The plugin reads monitors.toml as the source of truth for available monitors.
//! Each panel plugin instance stores only which monitor IDs it displays.
//! Live reload: plugin watches monitors.toml and rebuilds Config on change.

use anyhow::Result;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::PathBuf;

// =============================================================================
//  Ground Truth: MonitorsToml (from ~/Workspace/monitors.toml)
// =============================================================================

/// Parsed monitors.toml - the ground truth for all available monitors
#[derive(Debug, Clone, Deserialize)]
pub struct MonitorsToml {
    /// Metadata section
    pub meta: MonitorsMeta,

    /// Global defaults for post monitors (fade/blink timing)
    #[serde(default)]
    pub post_defaults: PostDefaults,

    /// Post monitors (event-driven blinkers)
    #[serde(default)]
    pub post: HashMap<String, PostMonitorDef>,

    /// Command monitors (periodic execution)
    #[serde(default)]
    pub command: HashMap<String, CommandMonitorDef>,

    /// File monitors (inotify polling)
    #[serde(default)]
    pub file: HashMap<String, FileMonitorDef>,

    /// Lanes - define layout for different panel instances
    ///
    /// Each lane contains a layout array with groups and spacers:
    /// - Array of strings = group (monitor IDs)
    /// - Number = spacer (pixels after previous group)
    ///
    /// Example:
    /// ```toml
    /// [lane.main]
    /// layout = [
    ///   ["post.sfx", "post.logging"],  # group
    ///   8,                              # spacer
    ///   ["post.keybinds"],              # group
    /// ]
    /// ```
    #[serde(default)]
    pub lane: HashMap<String, LaneDef>,

    /// Groups - DEPRECATED: use lanes instead
    /// Kept for backwards compatibility during migration
    #[serde(default)]
    pub group: HashMap<String, GroupDef>,
}

/// Metadata from monitors.toml
#[derive(Debug, Clone, Deserialize)]
pub struct MonitorsMeta {
    /// Plugin ID (for legacy compatibility, may be unused)
    #[serde(default)]
    pub plugin_id: Option<u32>,

    /// Font (Pango font description)
    pub font: Option<String>,

    /// Force single row layout
    #[serde(default = "default_true")]
    pub single_row: bool,
}

#[tracing::instrument]
fn default_true() -> bool {
    true
}

/// Global defaults for post monitors - applied when per-monitor value not set
#[derive(Debug, Clone, Deserialize)]
#[serde(default)]
pub struct PostDefaults {
    /// Blink on duration in ms (time at active color before fade out)
    pub blink_on_ms: u32,
    /// Blink off buffer duration in ms (double-tap juice)
    pub blink_off_ms: u32,
    /// Fade in duration in ms (0 = instant)
    pub fade_in_ms: u32,
    /// Fade out duration in ms (0 = instant)
    pub fade_out_ms: u32,
    /// Number of animation steps (higher = smoother, ~30 for 60fps)
    pub fade_steps: u32,
    /// Allow signal payload to override fade timing
    pub allow_caller_timing: bool,
}

impl Default for PostDefaults {
    #[tracing::instrument]
    fn default() -> Self {
        Self {
            blink_on_ms: 400,
            blink_off_ms: 75,
            fade_in_ms: 0,
            fade_out_ms: 0,
            fade_steps: 30,
            allow_caller_timing: false,
        }
    }
}

/// Post monitor definition from TOML
#[derive(Debug, Clone, Deserialize)]
pub struct PostMonitorDef {
    /// Label text (pango markup supported, e.g. FontAwesome icons)
    pub label: String,

    /// Default blink color (when signal doesn't specify)
    #[serde(default = "default_post_color")]
    pub default_color: String,

    /// Idle/dim color
    #[serde(default = "default_idle_color")]
    pub idle_color: String,

    /// Blink on duration in ms (overrides global default)
    pub blink_on_ms: Option<u32>,

    /// Blink off buffer duration in ms (overrides global default)
    pub blink_off_ms: Option<u32>,

    /// Fade in duration in ms (overrides global default)
    pub fade_in_ms: Option<u32>,

    /// Fade out duration in ms (overrides global default)
    pub fade_out_ms: Option<u32>,

    /// Number of animation steps (overrides global default)
    pub fade_steps: Option<u32>,

    /// Allow signal payload to override fade timing (overrides global default)
    pub allow_caller_timing: Option<bool>,
}

/// Command monitor definition from TOML
#[derive(Debug, Clone, Deserialize)]
pub struct CommandMonitorDef {
    /// Command to execute
    pub command: String,

    /// Interval between executions in ms
    #[serde(default = "default_interval")]
    pub interval_ms: u32,
}

/// File monitor definition from TOML
#[derive(Debug, Clone, Deserialize)]
pub struct FileMonitorDef {
    /// Path to watch
    pub path: String,

    /// Debounce interval in ms
    #[serde(default = "default_debounce")]
    pub debounce_ms: u32,
}

/// Group definition from TOML - defines display order and visual separation
///
/// Groups control how monitors are visually organized in the panel:
/// - `members`: List of monitor IDs in display order (e.g., "command.sol", "post.babel")
/// - `spacing`: Pixels of space after this group (visual separation from next group)
///
/// Future extensions (TODO: implement in richmon):
/// - `icon`: Group header icon (for collapsible mode)
/// - `tooltip`: Hover text for group
/// - `collapsed`: Start collapsed (show only icon)
/// - `visible_when`: Conditional visibility expression
/// - `click_action`: Command to run when group header clicked
#[derive(Debug, Clone, Deserialize)]
pub struct GroupDef {
    /// Monitor IDs in display order (e.g., ["command.sol", "command.eth"])
    #[serde(default)]
    pub members: Vec<String>,

    /// Pixels of space after this group
    #[serde(default = "default_group_spacing")]
    pub spacing: u32,

    /// Pixels of space between items within this group
    #[serde(default)]
    pub item_spacing: Option<u32>,

    /// Display order (lower = earlier). Groups without order sort after ordered groups.
    pub order: Option<u32>,
    // --- Future fields (reserved, not yet implemented) ---
    // #[serde(default)]
    // pub icon: Option<String>,
    // #[serde(default)]
    // pub tooltip: Option<String>,
    // #[serde(default)]
    // pub collapsed: bool,
    // #[serde(default)]
    // pub visible_when: Option<String>,
    // #[serde(default)]
    // pub click_action: Option<String>,
}

#[tracing::instrument]
fn default_group_spacing() -> u32 {
    8
}

/// Lane definition from TOML - defines a layout for a panel instance
///
/// Lanes replace the old group system with a more flexible inline layout.
/// Each element in `layout` is either a group (array of monitor IDs) or
/// a spacer (number of pixels).
#[derive(Debug, Clone, Deserialize)]
pub struct LaneDef {
    /// Layout elements: groups and spacers in display order
    ///
    /// - `["post.sfx", "post.logging"]` → group with these monitors
    /// - `8` → spacer of 8 pixels after previous group
    #[serde(default)]
    pub layout: Vec<LaneElement>,
}

/// Element in a lane layout - either a group of monitors or a spacer
#[derive(Debug, Clone)]
pub enum LaneElement {
    /// Group of monitor IDs to display together
    Group(Vec<String>),
    /// Spacer in pixels (applied as margin after previous group)
    Spacer(u32),
}

// Custom deserializer for LaneElement to handle mixed array/number in TOML
impl<'de> Deserialize<'de> for LaneElement {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        use serde::de::{self, SeqAccess, Visitor};

        struct LaneElementVisitor;

        impl<'de> Visitor<'de> for LaneElementVisitor {
            type Value = LaneElement;

            fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
                formatter.write_str("an array of strings (group) or a number (spacer)")
            }

            fn visit_u64<E>(self, value: u64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(LaneElement::Spacer(value as u32))
            }

            fn visit_i64<E>(self, value: i64) -> Result<Self::Value, E>
            where
                E: de::Error,
            {
                Ok(LaneElement::Spacer(value.max(0) as u32))
            }

            fn visit_seq<A>(self, mut seq: A) -> Result<Self::Value, A::Error>
            where
                A: SeqAccess<'de>,
            {
                let mut members = Vec::new();
                while let Some(item) = seq.next_element::<String>()? {
                    members.push(item);
                }
                Ok(LaneElement::Group(members))
            }
        }

        deserializer.deserialize_any(LaneElementVisitor)
    }
}

// Defaults
#[tracing::instrument]
fn default_interval() -> u32 {
    30000
}
#[tracing::instrument]
fn default_post_color() -> String {
    "@system".to_string()
}
#[tracing::instrument]
fn default_idle_color() -> String {
    "#555555".to_string()
}
#[tracing::instrument]
fn default_blink_on() -> u32 {
    400
}
#[tracing::instrument]
fn default_blink_off() -> u32 {
    75
}
#[tracing::instrument]
fn default_debounce() -> u32 {
    100
}

/// Resolve `@system` or `@theme_selected_bg_color` color references
///
/// Reads the system accent color from ~/Workspace/Data/system-accent.toml
/// which is generated by `just detect-accent` from the current GTK theme.
/// Falls back to a default amber color if the file is not available.
#[tracing::instrument]
fn resolve_color(color: &str) -> String {
    // Return as-is if not a reference
    if !color.starts_with('@') {
        return color.to_string();
    }

    // Check for system accent references
    if color == "@system" || color == "@theme_selected_bg_color" {
        // Try to load from Data/system-accent.toml
        if let Some(accent) = load_system_accent() {
            return accent;
        }
    }

    // Fallback: bright amber (visible, not red/green to avoid confusion)
    "#cca133".to_string()
}

/// Load system accent color from ~/Workspace/Data/system-accent.toml
#[tracing::instrument]
fn load_system_accent() -> Option<String> {
    let path = dirs::home_dir()?
        .join("Workspace")
        .join("Data")
        .join("system-accent.toml");

    let content = std::fs::read_to_string(&path).ok()?;

    // Simple TOML parsing - look for accent = "#..."
    for line in content.lines() {
        let line = line.trim();
        if line.starts_with("accent") {
            if let Some(value) = line.split('=').nth(1) {
                let value = value.trim().trim_matches('"');
                if value.starts_with('#') {
                    return Some(value.to_string());
                }
            }
        }
    }

    None
}

impl MonitorsToml {
    /// Standard path to monitors.toml (Spaceship ground truth)
    #[tracing::instrument]
    pub fn default_path() -> PathBuf {
        // ~/Workspace/monitors.toml
        dirs::home_dir()
            .unwrap_or_else(|| PathBuf::from("/home"))
            .join("Workspace")
            .join("monitors.toml")
    }

    /// Load monitors.toml from default path
    #[tracing::instrument]
    pub fn load() -> Result<Self> {
        Self::load_from(&Self::default_path())
    }

    /// Load monitors.toml from a specific path
    #[tracing::instrument(skip_all)]
    pub fn load_from(path: &PathBuf) -> Result<Self> {
        let content = std::fs::read_to_string(path)?;
        let config: MonitorsToml = toml::from_str(&content)?;
        Ok(config)
    }

    /// List all available monitor IDs
    #[tracing::instrument(skip(self))]
    pub fn available_ids(&self) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();

        // Post monitors: prefixed with "post."
        for channel in self.post.keys() {
            ids.push(format!("post.{}", channel));
        }

        // Command monitors: prefixed with "command."
        for id in self.command.keys() {
            ids.push(format!("command.{}", id));
        }

        // File monitors: prefixed with "file."
        for id in self.file.keys() {
            ids.push(format!("file.{}", id));
        }

        ids.sort();
        ids
    }

    /// Resolve a monitor ID to a DataSource
    ///
    /// Returns the full prefixed ID (e.g., "post.babel", "command.sol") to match group member IDs.
    #[tracing::instrument(skip(self))]
    pub fn resolve(&self, monitor_id: &str) -> Option<(String, DataSource)> {
        if let Some(channel) = monitor_id.strip_prefix("post.") {
            if let Some(def) = self.post.get(channel) {
                // Apply global defaults with per-monitor overrides
                let defaults = &self.post_defaults;
                // Return full prefixed ID to match group member references
                return Some((
                    monitor_id.to_string(),
                    DataSource::Post {
                        channel: channel.to_string(),
                        label: def.label.clone(),
                        icon: None,
                        // Resolve @system and @theme_selected_bg_color to actual hex colors
                        default_color: resolve_color(&def.default_color),
                        idle_color: resolve_color(&def.idle_color),
                        blink_on_ms: def.blink_on_ms.unwrap_or(defaults.blink_on_ms),
                        blink_off_ms: def.blink_off_ms.unwrap_or(defaults.blink_off_ms),
                        fade_in_ms: def.fade_in_ms.unwrap_or(defaults.fade_in_ms),
                        fade_out_ms: def.fade_out_ms.unwrap_or(defaults.fade_out_ms),
                        fade_steps: def.fade_steps.unwrap_or(defaults.fade_steps),
                        allow_caller_timing: def
                            .allow_caller_timing
                            .unwrap_or(defaults.allow_caller_timing),
                    },
                ));
            }
        }

        if let Some(id) = monitor_id.strip_prefix("command.") {
            if let Some(def) = self.command.get(id) {
                // Return full prefixed ID to match group member references
                return Some((
                    monitor_id.to_string(),
                    DataSource::Command {
                        command: def.command.clone(),
                        interval_ms: def.interval_ms,
                    },
                ));
            }
        }

        if let Some(id) = monitor_id.strip_prefix("file.") {
            if let Some(def) = self.file.get(id) {
                // Return full prefixed ID to match group member references
                return Some((
                    monitor_id.to_string(),
                    DataSource::File {
                        path: def.path.clone(),
                        debounce_ms: def.debounce_ms,
                    },
                ));
            }
        }

        None
    }
}

// =============================================================================
//  Instance Config: Per-plugin-instance settings
// =============================================================================

/// Per-panel-instance configuration
///
/// Stored in ~/.config/xfce4/panel/richmon-<id>.json
/// Contains only which monitors this instance displays, not the monitor definitions.
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct InstanceConfig {
    /// Lane to display (e.g., "main", "crypto")
    /// If set, uses the lane's layout for groups and monitors
    #[serde(default)]
    pub lane: Option<String>,

    /// Monitor IDs to display - DEPRECATED: use lane instead
    /// Kept for backwards compatibility, ignored if lane is set
    #[serde(default)]
    pub monitor_ids: Vec<String>,

    /// Whether to show a label (from legacy genmon)
    #[serde(default)]
    pub use_label: bool,

    /// Label text (from legacy genmon)
    #[serde(default)]
    pub label: String,
}

impl Default for InstanceConfig {
    #[tracing::instrument]
    fn default() -> Self {
        Self {
            lane: None,
            monitor_ids: vec![],
            use_label: false,
            label: String::new(),
        }
    }
}

impl InstanceConfig {
    /// Load instance config from JSON file
    #[tracing::instrument(skip_all)]
    pub fn load(path: &PathBuf) -> Result<Self> {
        if path.exists() {
            let content = std::fs::read_to_string(path)?;
            let config: InstanceConfig = serde_json::from_str(&content)?;
            Ok(config)
        } else {
            Ok(InstanceConfig::default())
        }
    }

    /// Save instance config to JSON file
    #[tracing::instrument(skip_all)]
    pub fn save(&self, path: &PathBuf) -> Result<()> {
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(self)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}

// =============================================================================
//  Runtime Config: Built from MonitorsToml + InstanceConfig
// =============================================================================

/// Runtime plugin configuration (what the app actually uses)
#[derive(Debug, Clone)]
pub struct Config {
    /// Monitor items (resolved from MonitorsToml)
    pub items: Vec<MonitorItem>,

    /// Groups (resolved from MonitorsToml, defines display order and spacing)
    pub groups: Vec<Group>,

    /// Whether to show a label
    pub use_label: bool,

    /// Label text
    pub label: String,

    /// Font (Pango font description, from MonitorsToml meta)
    pub font: Option<String>,

    /// Force single row layout (from MonitorsToml meta)
    pub single_row: bool,
}

/// Runtime group definition - resolved from MonitorsToml
///
/// Groups define display order and visual separation between monitor sets.
/// Monitors not in any group are hidden. Group order = display order.
#[derive(Debug, Clone)]
pub struct Group {
    /// Group identifier
    pub id: String,

    /// Member monitor IDs in display order
    pub members: Vec<String>,

    /// Pixels of space after this group (before next group)
    pub spacing: u32,

    /// Pixels of space between items within this group (None = default 6px)
    pub item_spacing: Option<u32>,

    /// Display order (lower = earlier). None sorts after numbered groups.
    pub order: Option<u32>,
    // --- Future fields (TODO: implement when needed) ---
    // pub icon: Option<String>,
    // pub tooltip: Option<String>,
    // pub collapsed: bool,
    // pub visible_when: Option<String>,
    // pub click_action: Option<String>,
}

impl Default for Config {
    #[tracing::instrument]
    fn default() -> Self {
        Config {
            items: vec![],
            groups: vec![],
            use_label: false,
            label: String::new(),
            font: None,
            single_row: true,
        }
    }
}

impl Config {
    /// Build runtime Config from MonitorsToml + InstanceConfig
    ///
    /// If instance.lane is set, uses the lane's layout to build groups.
    /// Otherwise, falls back to deprecated group-based approach.
    #[tracing::instrument(skip_all)]
    pub fn build(toml: &MonitorsToml, instance: &InstanceConfig) -> Self {
        // Try lane-based config first (new style)
        if let Some(lane_name) = &instance.lane {
            if let Some(lane) = toml.lane.get(lane_name) {
                return Self::build_from_lane(toml, instance, lane_name, lane);
            } else {
                tracing::warn!(
                    "Lane '{}' not found in monitors.toml, falling back to groups",
                    lane_name
                );
            }
        }

        // Fallback: deprecated group-based approach
        Self::build_from_groups(toml, instance)
    }

    /// Build config from lane layout (new style)
    ///
    /// Lane layout is a sequence of groups and spacers:
    /// - Group: array of monitor IDs
    /// - Spacer: number (pixels after previous group)
    #[tracing::instrument(skip_all)]
    fn build_from_lane(
        toml: &MonitorsToml,
        instance: &InstanceConfig,
        lane_name: &str,
        lane: &LaneDef,
    ) -> Self {
        let mut items = Vec::new();
        let mut groups = Vec::new();
        let mut group_idx = 0;

        // Parse layout: groups get spacing from the next Spacer element
        let mut pending_group: Option<Vec<String>> = None;

        for element in &lane.layout {
            match element {
                LaneElement::Group(members) => {
                    // If there's a pending group without spacer, finalize it with 0 spacing
                    if let Some(prev_members) = pending_group.take() {
                        groups.push(Group {
                            id: format!("{}_{}", lane_name, group_idx),
                            members: prev_members,
                            spacing: 0,
                            item_spacing: None,
                            order: None, // order is implicit from position
                        });
                        group_idx += 1;
                    }
                    pending_group = Some(members.clone());
                }
                LaneElement::Spacer(pixels) => {
                    // Finalize pending group with this spacer
                    if let Some(prev_members) = pending_group.take() {
                        groups.push(Group {
                            id: format!("{}_{}", lane_name, group_idx),
                            members: prev_members,
                            spacing: *pixels,
                            item_spacing: None,
                            order: None,
                        });
                        group_idx += 1;
                    }
                    // Spacer without preceding group is ignored (or could be leading margin)
                }
            }
        }

        // Finalize last pending group (no trailing spacer)
        if let Some(prev_members) = pending_group.take() {
            groups.push(Group {
                id: format!("{}_{}", lane_name, group_idx),
                members: prev_members,
                spacing: 0,
                item_spacing: None,
                order: None,
            });
        }

        // Resolve all monitor IDs from all groups
        let all_monitor_ids: Vec<String> = groups
            .iter()
            .flat_map(|g| g.members.iter().cloned())
            .collect();

        for monitor_id in &all_monitor_ids {
            if let Some((id, source)) = toml.resolve(monitor_id) {
                items.push(MonitorItem {
                    id,
                    source,
                    format: None,
                });
            } else {
                tracing::warn!("Monitor not found in monitors.toml: {}", monitor_id);
            }
        }

        tracing::debug!(
            "Config built from lane '{}': {} items, {} groups",
            lane_name,
            items.len(),
            groups.len()
        );

        Config {
            items,
            groups,
            use_label: instance.use_label,
            label: instance.label.clone(),
            font: toml.meta.font.clone(),
            single_row: toml.meta.single_row,
        }
    }

    /// Build config from deprecated group definitions (backwards compat)
    #[tracing::instrument(skip_all)]
    fn build_from_groups(toml: &MonitorsToml, instance: &InstanceConfig) -> Self {
        let mut items = Vec::new();

        for monitor_id in &instance.monitor_ids {
            if let Some((id, source)) = toml.resolve(monitor_id) {
                items.push(MonitorItem {
                    id,
                    source,
                    format: None,
                });
            } else {
                tracing::warn!("Monitor not found in monitors.toml: {}", monitor_id);
            }
        }

        // Resolve groups from TOML (deprecated)
        let mut groups: Vec<Group> = toml
            .group
            .iter()
            .map(|(name, def)| Group {
                id: name.clone(),
                members: def.members.clone(),
                spacing: def.spacing,
                item_spacing: def.item_spacing,
                order: def.order,
            })
            .collect();

        // Sort groups by order field (lower = earlier), then alphabetically
        groups.sort_by(|a, b| match (a.order, b.order) {
            (Some(ao), Some(bo)) => ao.cmp(&bo),
            (Some(_), None) => std::cmp::Ordering::Less,
            (None, Some(_)) => std::cmp::Ordering::Greater,
            (None, None) => a.id.cmp(&b.id),
        });

        tracing::debug!(
            "Config built from groups (deprecated): {} items, {} groups",
            items.len(),
            groups.len()
        );

        Config {
            items,
            groups,
            use_label: instance.use_label,
            label: instance.label.clone(),
            font: toml.meta.font.clone(),
            single_row: toml.meta.single_row,
        }
    }

    /// Load legacy JSON config (for migration)
    #[tracing::instrument(skip_all)]
    pub fn load_legacy(path: &PathBuf) -> Result<Self> {
        if path.exists() {
            let content = std::fs::read_to_string(path)?;
            let config: LegacyConfig = serde_json::from_str(&content)?;
            Ok(config.into())
        } else {
            Ok(Config::default())
        }
    }

    /// Save as legacy JSON config (for compatibility)
    #[tracing::instrument(skip_all)]
    pub fn save_legacy(&self, path: &PathBuf) -> Result<()> {
        let legacy: LegacyConfig = self.clone().into();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let content = serde_json::to_string_pretty(&legacy)?;
        std::fs::write(path, content)?;
        Ok(())
    }
}

// =============================================================================
//  MonitorItem & DataSource (internal runtime types)
// =============================================================================

/// A single monitor item with its data source
#[derive(Debug, Clone)]
pub struct MonitorItem {
    /// Unique identifier for this item
    pub id: String,

    /// Data source configuration
    pub source: DataSource,

    /// Optional display format override
    pub format: Option<String>,
}

/// How to get data for a monitor item
#[derive(Debug, Clone)]
pub enum DataSource {
    /// Run a command on an interval
    Command { command: String, interval_ms: u32 },

    /// Poll a file for changes
    File { path: String, debounce_ms: u32 },

    /// Read from a Unix socket
    Socket { path: String },

    /// Read from a named pipe/FIFO
    Fifo { path: String },

    /// Subscribe to D-Bus signal
    Dbus {
        bus: String,
        path: String,
        interface: String,
        signal: String,
    },

    /// Post monitor - event-driven blinker with optional fade effects
    Post {
        channel: String,
        label: String,
        icon: Option<String>,
        default_color: String,
        idle_color: String,
        blink_on_ms: u32,
        blink_off_ms: u32,
        /// Fade in duration (0 = instant)
        fade_in_ms: u32,
        /// Fade out duration (0 = instant)
        fade_out_ms: u32,
        /// Animation steps for fades
        fade_steps: u32,
        /// Allow caller to override fade timing via signal payload
        allow_caller_timing: bool,
    },
}

// =============================================================================
//  Legacy Config (for JSON compatibility/migration)
// =============================================================================

/// Legacy JSON config format (for migration from old format)
#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct LegacyConfig {
    pub items: Vec<LegacyMonitorItem>,
    #[serde(default)]
    pub groups: Vec<LegacyGroup>,
    pub use_label: bool,
    pub label: String,
    pub font: Option<String>,
    pub single_row: bool,
}

/// Legacy group format for JSON serialization
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyGroup {
    pub id: String,
    pub members: Vec<String>,
    #[serde(default = "default_group_spacing")]
    pub spacing: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegacyMonitorItem {
    pub id: String,
    pub source: LegacyDataSource,
    pub format: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum LegacyDataSource {
    Command {
        command: String,
        #[serde(default = "default_interval")]
        interval_ms: u32,
    },
    File {
        path: String,
        #[serde(default = "default_debounce")]
        debounce_ms: u32,
    },
    Socket {
        path: String,
    },
    Fifo {
        path: String,
    },
    Dbus {
        #[serde(default = "default_bus")]
        bus: String,
        path: String,
        interface: String,
        signal: String,
    },
    Post {
        channel: String,
        label: String,
        #[serde(default)]
        icon: Option<String>,
        #[serde(default = "default_post_color")]
        default_color: String,
        #[serde(default = "default_idle_color")]
        idle_color: String,
        #[serde(default = "default_blink_on")]
        blink_on_ms: u32,
        #[serde(default = "default_blink_off")]
        blink_off_ms: u32,
        #[serde(default)]
        fade_in_ms: u32,
        #[serde(default)]
        fade_out_ms: u32,
        #[serde(default = "default_fade_steps")]
        fade_steps: u32,
        #[serde(default)]
        allow_caller_timing: bool,
    },
}

#[tracing::instrument]
fn default_fade_steps() -> u32 {
    30
}

#[tracing::instrument]
fn default_bus() -> String {
    "session".to_string()
}

impl Default for LegacyConfig {
    #[tracing::instrument]
    fn default() -> Self {
        LegacyConfig {
            items: vec![],
            groups: vec![],
            use_label: false,
            label: String::new(),
            font: None,
            single_row: true,
        }
    }
}

// Conversion from LegacyConfig to Config
impl From<LegacyConfig> for Config {
    #[tracing::instrument(skip_all)]
    fn from(legacy: LegacyConfig) -> Self {
        Config {
            items: legacy
                .items
                .into_iter()
                .map(|item| MonitorItem {
                    id: item.id,
                    source: item.source.into(),
                    format: item.format,
                })
                .collect(),
            groups: legacy
                .groups
                .into_iter()
                .map(|g| Group {
                    id: g.id,
                    members: g.members,
                    spacing: g.spacing,
                    item_spacing: None, // Legacy format doesn't have item_spacing
                    order: None,        // Legacy format doesn't have explicit ordering
                })
                .collect(),
            use_label: legacy.use_label,
            label: legacy.label,
            font: legacy.font,
            single_row: legacy.single_row,
        }
    }
}

impl From<LegacyDataSource> for DataSource {
    #[tracing::instrument(skip_all)]
    fn from(legacy: LegacyDataSource) -> Self {
        match legacy {
            LegacyDataSource::Command {
                command,
                interval_ms,
            } => DataSource::Command {
                command,
                interval_ms,
            },
            LegacyDataSource::File { path, debounce_ms } => DataSource::File { path, debounce_ms },
            LegacyDataSource::Socket { path } => DataSource::Socket { path },
            LegacyDataSource::Fifo { path } => DataSource::Fifo { path },
            LegacyDataSource::Dbus {
                bus,
                path,
                interface,
                signal,
            } => DataSource::Dbus {
                bus,
                path,
                interface,
                signal,
            },
            LegacyDataSource::Post {
                channel,
                label,
                icon,
                default_color,
                idle_color,
                blink_on_ms,
                blink_off_ms,
                fade_in_ms,
                fade_out_ms,
                fade_steps,
                allow_caller_timing,
            } => DataSource::Post {
                channel,
                label,
                icon,
                default_color,
                idle_color,
                blink_on_ms,
                blink_off_ms,
                fade_in_ms,
                fade_out_ms,
                fade_steps,
                allow_caller_timing,
            },
        }
    }
}

// Conversion from Config to LegacyConfig (for saving)
impl From<Config> for LegacyConfig {
    #[tracing::instrument(skip_all)]
    fn from(config: Config) -> Self {
        LegacyConfig {
            items: config
                .items
                .into_iter()
                .map(|item| LegacyMonitorItem {
                    id: item.id,
                    source: item.source.into(),
                    format: item.format,
                })
                .collect(),
            groups: config
                .groups
                .into_iter()
                .map(|g| LegacyGroup {
                    id: g.id,
                    members: g.members,
                    spacing: g.spacing,
                })
                .collect(),
            use_label: config.use_label,
            label: config.label,
            font: config.font,
            single_row: config.single_row,
        }
    }
}

impl From<DataSource> for LegacyDataSource {
    #[tracing::instrument(skip_all)]
    fn from(source: DataSource) -> Self {
        match source {
            DataSource::Command {
                command,
                interval_ms,
            } => LegacyDataSource::Command {
                command,
                interval_ms,
            },
            DataSource::File { path, debounce_ms } => LegacyDataSource::File { path, debounce_ms },
            DataSource::Socket { path } => LegacyDataSource::Socket { path },
            DataSource::Fifo { path } => LegacyDataSource::Fifo { path },
            DataSource::Dbus {
                bus,
                path,
                interface,
                signal,
            } => LegacyDataSource::Dbus {
                bus,
                path,
                interface,
                signal,
            },
            DataSource::Post {
                channel,
                label,
                icon,
                default_color,
                idle_color,
                blink_on_ms,
                blink_off_ms,
                fade_in_ms,
                fade_out_ms,
                fade_steps,
                allow_caller_timing,
            } => LegacyDataSource::Post {
                channel,
                label,
                icon,
                default_color,
                idle_color,
                blink_on_ms,
                blink_off_ms,
                fade_in_ms,
                fade_out_ms,
                fade_steps,
                allow_caller_timing,
            },
        }
    }
}

// =============================================================================
//  Legacy genmon import (kept for migration)
// =============================================================================

impl Config {
    /// Import from genmon xfconf settings (single command → single item)
    #[tracing::instrument]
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
            .args([
                "-c",
                "xfce4-panel",
                "-p",
                &format!("{}/update-period", base),
            ])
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
                source: DataSource::Command {
                    command,
                    interval_ms,
                },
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
                let val = String::from_utf8_lossy(&output.stdout)
                    .trim()
                    .to_lowercase();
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
