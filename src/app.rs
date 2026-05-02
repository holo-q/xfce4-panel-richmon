//! Application state machine
//!
//! Elm-inspired architecture with centralized state and message passing.

use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::config::{Config, DataSource, InstanceConfig, MonitorsToml};
use crate::exec::{
    CommandRunner, DbusEvent, DbusManager, DbusSpec, FileChangeEvent, FileWatcherManager,
    StreamEvent, StreamManager,
};
use crate::output::{ParsedOutput, Parser};
use crate::ui::PanelWidget;
use crate::xfce::XfcePanelPlugin;

/// Post monitor blink state machine
///
/// State transitions (with fade):
/// - IDLE --[signal]--> FADING_IN --[complete]--> BLINK_ON --[timeout]--> FADING_OUT --[complete]--> IDLE
/// - Any fade state --[signal]--> restart fade from current color
/// - BLINK_ON --[signal]--> BLINK_OFF_BUFFER (double-tap juice: brief off before new blink)
/// - BLINK_OFF_BUFFER --[timeout]--> BLINK_ON
///
/// When fade_in_ms/fade_out_ms is 0, transitions are instant (no fade state).
#[derive(Debug, Clone, PartialEq)]
pub enum PostBlinkState {
    /// Idle - showing dim/idle color
    Idle,
    /// Fading in - transitioning from idle to active color
    FadingIn {
        target_color: String,
        progress: f32,      // 0.0 to 1.0
        start_time_ms: u64, // glib::monotonic_time() / 1000 at start
    },
    /// Blink on - showing active color (waiting for timeout to fade out)
    /// effective_fade_out_ms: caller-overridden fade_out duration (or default if no override)
    BlinkOn {
        color: String,
        effective_fade_out_ms: u32,
    },
    /// Fading out - transitioning from active to idle color
    FadingOut {
        from_color: String,
        progress: f32, // 0.0 to 1.0
        start_time_ms: u64,
    },
    /// Brief off buffer between rapid signals (double-tap juice)
    BlinkOffBuffer { pending_color: String },
}

/// Parse a hex color string to RGB components
#[tracing::instrument]
fn parse_hex_color(hex: &str) -> Option<(u8, u8, u8)> {
    let hex = hex.trim_start_matches('#');
    if hex.len() != 6 {
        return None;
    }
    let r = u8::from_str_radix(&hex[0..2], 16).ok()?;
    let g = u8::from_str_radix(&hex[2..4], 16).ok()?;
    let b = u8::from_str_radix(&hex[4..6], 16).ok()?;
    Some((r, g, b))
}

/// Interpolate between two colors (linear RGB lerp)
#[tracing::instrument]
fn lerp_color(from: &str, to: &str, t: f32) -> String {
    let t = t.clamp(0.0, 1.0);

    let (r1, g1, b1) = parse_hex_color(from).unwrap_or((85, 85, 85)); // #555555
    let (r2, g2, b2) = parse_hex_color(to).unwrap_or((255, 102, 0)); // #ff6600

    let r = (r1 as f32 + (r2 as f32 - r1 as f32) * t) as u8;
    let g = (g1 as f32 + (g2 as f32 - g1 as f32) * t) as u8;
    let b = (b1 as f32 + (b2 as f32 - b1 as f32) * t) as u8;

    format!("#{:02x}{:02x}{:02x}", r, g, b)
}

/// Signal payload overrides for caller-controlled timing
/// Parsed from semicolon-delimited format: "#ff6600;fade_in=50;fade_out=400;blink_on=200"
#[derive(Debug, Default, Clone)]
pub struct SignalOverrides {
    pub fade_in_ms: Option<u32>,
    pub fade_out_ms: Option<u32>,
    pub blink_on_ms: Option<u32>,
}

impl SignalOverrides {
    /// Parse signal payload into color and overrides
    /// Format: "#ff6600" or "#ff6600;fade_in=50;fade_out=400;blink_on=200"
    #[tracing::instrument]
    pub fn parse(data: &str) -> (Option<String>, SignalOverrides) {
        let parts: Vec<&str> = data.split(';').collect();
        let mut overrides = SignalOverrides::default();

        // First part is color (if starts with #)
        let color = if parts.first().map(|s| s.starts_with('#')).unwrap_or(false) {
            Some(parts[0].to_string())
        } else {
            None
        };

        // Parse key=value pairs
        for part in parts.iter().skip(if color.is_some() { 1 } else { 0 }) {
            if let Some((key, val)) = part.split_once('=') {
                if let Ok(ms) = val.parse::<u32>() {
                    match key.trim() {
                        "fade_in" => overrides.fade_in_ms = Some(ms),
                        "fade_out" => overrides.fade_out_ms = Some(ms),
                        "blink_on" => overrides.blink_on_ms = Some(ms),
                        _ => {} // Ignore unknown keys
                    }
                }
            }
        }

        (color, overrides)
    }
}

/// Per-indicator state within a post monitor (for multi-indicator manifests)
/// Each indicator has independent blink state and timing
#[derive(Debug)]
pub struct SubIndicator {
    pub id: String,
    pub blink_state: PostBlinkState,
    pub color: String,
    /// Per-indicator fade overrides (None = use parent defaults)
    pub fade_in_ms: Option<u32>,
    pub fade_out_ms: Option<u32>,
    pub blink_on_ms: Option<u32>,
    /// XFCE workspace number for grouping indicators with visual spacing
    pub workspace: Option<i32>,
    /// X position on screen for left-to-right sorting within workspace
    pub x_pos: Option<i32>,
    /// Ring glow intensity (0.0-1.0) - animated aura during token output
    pub ring_intensity: f64,
    /// Optional ring color for durable semantic state from babel.
    /// Plain rings are pulses; colored rings persist until cleared by a later event.
    pub ring_color: Option<String>,
    /// Whether to show outline border (e.g., for question state)
    pub has_outline: bool,
    /// Size multiplier (1.0 = default)
    pub scale: f64,
    /// Active timer for this indicator
    pub timer_id: Option<glib::SourceId>,
}

/// Manifest payload - full state snapshot from provider
/// Format: {"session-id": "#color", "other-id": {"color": "#fff", "fade_out": 400}}
#[derive(Debug, Clone, Default)]
pub struct Manifest {
    pub indicators: std::collections::HashMap<String, ManifestEntry>,
}

/// Single entry in a manifest - either simple color or full config
#[derive(Debug, Clone)]
pub struct ManifestEntry {
    pub color: String,
    pub fade_in_ms: Option<u32>,
    pub fade_out_ms: Option<u32>,
    pub blink_on_ms: Option<u32>,
    /// XFCE workspace number for grouping indicators with visual spacing
    pub workspace: Option<i32>,
}

impl Manifest {
    /// Parse JSON manifest payload
    /// Supports: {"id": "#color"} or {"id": {"color": "#fff", "fade_out": 400}}
    pub fn parse(data: &str) -> Option<Self> {
        let data = data.trim();
        if !data.starts_with('{') {
            return None;
        }

        let json: serde_json::Value = serde_json::from_str(data).ok()?;
        let obj = json.as_object()?;

        let mut indicators = std::collections::HashMap::new();
        for (id, value) in obj {
            let entry = match value {
                // Simple: {"id": "#ff6600"}
                serde_json::Value::String(color) => ManifestEntry {
                    color: color.clone(),
                    fade_in_ms: None,
                    fade_out_ms: None,
                    blink_on_ms: None,
                    workspace: None,
                },
                // Full: {"id": {"color": "#ff6600", "fade_out": 400, "workspace": 10}}
                serde_json::Value::Object(obj) => ManifestEntry {
                    color: obj
                        .get("color")
                        .and_then(|v| v.as_str())
                        .unwrap_or("#ff6600")
                        .to_string(),
                    fade_in_ms: obj
                        .get("fade_in")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as u32),
                    fade_out_ms: obj
                        .get("fade_out")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as u32),
                    blink_on_ms: obj
                        .get("blink_on")
                        .and_then(|v| v.as_u64())
                        .map(|v| v as u32),
                    workspace: obj
                        .get("workspace")
                        .and_then(|v| v.as_i64())
                        .map(|v| v as i32),
                },
                _ => continue,
            };
            indicators.insert(id.clone(), entry);
        }

        Some(Manifest { indicators })
    }
}

/// Indicator event from babel - incremental updates
/// Format: {"type":"Set","id":"k5","color":"#f0c040","workspace":4,"ring_intensity":0.5}
#[derive(Debug, Clone)]
pub enum IndicatorEvent {
    Set {
        id: String,
        color: String,
        workspace: u32,
        x_pos: Option<i32>,
        /// Ring glow intensity (0.0-1.0) - animated aura during token output
        ring_intensity: f64,
        /// Optional hex color for durable semantic ring state
        ring_color: Option<String>,
        /// Whether to show outline border (e.g., for question state)
        has_outline: bool,
        /// Size multiplier (1.0 = default)
        scale: f64,
    },
    Remove {
        id: String,
    },
    Clear,
}

impl IndicatorEvent {
    /// Parse JSON indicator event
    pub fn parse(data: &str) -> Option<Self> {
        let json: serde_json::Value = serde_json::from_str(data).ok()?;
        let obj = json.as_object()?;

        match obj.get("type")?.as_str()? {
            "Set" => Some(IndicatorEvent::Set {
                id: obj.get("id")?.as_str()?.to_string(),
                color: obj.get("color")?.as_str()?.to_string(),
                workspace: obj.get("workspace")?.as_u64()? as u32,
                x_pos: obj.get("x_pos").and_then(|v| v.as_i64()).map(|x| x as i32),
                ring_intensity: obj
                    .get("ring_intensity")
                    .and_then(|v| v.as_f64())
                    .unwrap_or(0.0),
                ring_color: obj
                    .get("ring_color")
                    .and_then(|v| v.as_str())
                    .map(str::to_string),
                has_outline: obj
                    .get("has_outline")
                    .and_then(|v| v.as_bool())
                    .unwrap_or(false),
                scale: obj.get("scale").and_then(|v| v.as_f64()).unwrap_or(1.0),
            }),
            "Remove" => Some(IndicatorEvent::Remove {
                id: obj.get("id")?.as_str()?.to_string(),
            }),
            "Clear" => Some(IndicatorEvent::Clear),
            _ => None,
        }
    }
}

/// Parsed signal payload - legacy, manifest, or indicator event
#[derive(Debug)]
pub enum SignalPayload {
    /// Legacy: single color with optional overrides
    Single {
        color: Option<String>,
        overrides: SignalOverrides,
    },
    /// Manifest: multiple indicators with per-indicator state (full state)
    Manifest(Manifest),
    /// Indicator event: incremental update from babel
    Event(IndicatorEvent),
}

impl SignalPayload {
    /// Parse signal data - auto-detects format
    pub fn parse(data: &str) -> Self {
        // Try indicator event first (has "type" field)
        if let Some(event) = IndicatorEvent::parse(data) {
            return SignalPayload::Event(event);
        }
        // Try manifest (JSON object without "type")
        if let Some(manifest) = Manifest::parse(data) {
            return SignalPayload::Manifest(manifest);
        }
        // Fall back to legacy format
        let (color, overrides) = SignalOverrides::parse(data);
        SignalPayload::Single { color, overrides }
    }
}

/// Post monitor state
/// Supports both legacy single-indicator mode and manifest-based multi-indicator mode
#[derive(Debug)]
pub struct PostState {
    /// Legacy single-indicator blink state (used when no manifest)
    pub blink_state: PostBlinkState,
    /// Multi-indicator states (keyed by session ID from manifest)
    /// When populated, overrides single blink_state for rendering
    pub sub_indicators: std::collections::HashMap<String, SubIndicator>,
    pub label: String,
    pub icon: Option<String>,
    pub default_color: String,
    pub idle_color: String,
    pub blink_on_ms: u32,
    pub blink_off_ms: u32,
    /// Fade in duration (0 = instant)
    pub fade_in_ms: u32,
    /// Fade out duration (0 = instant)
    pub fade_out_ms: u32,
    /// Animation steps for fades
    pub fade_steps: u32,
    /// Allow caller to override fade timing via signal payload
    pub allow_caller_timing: bool,
    /// Active timer source ID (if any) - legacy single mode
    pub timer_id: Option<glib::SourceId>,
}

/// Application events
#[derive(Debug)]
pub enum AppEvent {
    /// Timer fired for a specific item
    Poll { item_id: String },
    /// Item data updated (from command, file, socket, etc.)
    ItemOutput { item_id: String, output: String },
    /// Item data fetch failed
    ItemError { item_id: String, error: String },
    /// File changed (from inotify watcher)
    FileChanged(FileChangeEvent),
    /// Stream data received (from socket/FIFO)
    StreamData(StreamEvent),
    /// D-Bus signal received
    DbusSignal(DbusEvent),
    /// Post monitor signal received
    /// Payload can be legacy (single color) or manifest (JSON with multiple indicators)
    PostSignal {
        item_id: String,
        payload: SignalPayload,
    },
    /// Post blink timer expired (blink_on duration complete)
    PostBlinkTimeout { item_id: String },
    /// Post fade animation tick (~16ms interval during fades)
    PostFadeTick { item_id: String },
    /// monitors.toml changed (ground truth live reload)
    MonitorsTomlChanged,
    /// Restart all timers/watchers (after config change adds new monitors)
    RestartTimers,
    /// Initial render after startup
    InitialRender,
    /// Manual refresh requested (via remote-event)
    Refresh,
    /// Panel orientation changed
    OrientationChanged(gtk::Orientation),
    /// Active XFCE workspace changed
    ActiveWorkspaceChanged,
    /// Panel size changed
    SizeChanged(i32),
    /// Open configuration dialog
    Configure,
    /// Save configuration
    Save,
    /// Cleanup and exit
    Free,
}

/// Application state
pub struct AppState {
    /// Runtime config (built from MonitorsToml + InstanceConfig)
    pub config: Config,
    /// Path to instance config JSON
    pub config_path: Option<std::path::PathBuf>,
    /// Instance-specific config (which monitors to display)
    pub instance_config: InstanceConfig,
    /// Path to monitors.toml (Spaceship ground truth)
    pub monitors_toml_path: std::path::PathBuf,
    pub orientation: gtk::Orientation,
    pub size: i32,
    /// Parsed output per item (keyed by item id)
    pub item_outputs: HashMap<String, ParsedOutput>,
    /// Last error per item
    pub item_errors: HashMap<String, String>,
    /// Post monitor states (keyed by item id)
    pub post_states: HashMap<String, PostState>,
    /// Active XFCE workspace number from WNCK.
    ///
    /// Post providers emit domain facts such as `workspace`; richmon combines
    /// them with this WM-owned truth to emit semantic `highlight_bg` render
    /// hints. Providers never customize highlight colors or style.
    pub active_workspace: Option<i32>,
}

/// Main application
pub struct App {
    plugin: XfcePanelPlugin,
    state: Rc<RefCell<AppState>>,
    widget: PanelWidget,
    tx: glib::Sender<AppEvent>,
    timer_id: Rc<RefCell<Option<glib::SourceId>>>,
    /// File watcher manager (optional - only created if there are File sources)
    file_watcher: Option<Rc<FileWatcherManager>>,
    /// Stream manager (optional - only created if there are Socket/FIFO sources)
    stream_manager: Option<Rc<StreamManager>>,
    /// D-Bus manager (optional - only created if there are Dbus sources)
    dbus_manager: Option<Rc<DbusManager>>,
    /// Watcher for monitors.toml (ground truth live reload)
    #[allow(dead_code)]
    monitors_toml_watcher: Option<notify::RecommendedWatcher>,
}

impl App {
    /// Start the application
    #[tracing::instrument(skip_all)]
    pub fn start(plugin: XfcePanelPlugin) {
        // Load monitors.toml (Spaceship ground truth)
        let monitors_toml_path = MonitorsToml::default_path();
        let monitors_toml = MonitorsToml::load().unwrap_or_else(|e| {
            tracing::warn!("Failed to load monitors.toml: {} - using empty config", e);
            MonitorsToml {
                meta: crate::config::MonitorsMeta {
                    plugin_id: None,
                    font: None,
                    single_row: true,
                },
                post_defaults: Default::default(),
                post: HashMap::new(),
                command: HashMap::new(),
                file: HashMap::new(),
                lane: HashMap::new(),
                group: HashMap::new(),
            }
        });

        // Load instance config (which monitors this instance displays)
        // monitors.toml is the complete source of truth - use ALL available monitors
        // This allows adding new monitors without panel restart or config file editing
        let config_path = plugin.config_path();
        let mut instance_config = config_path
            .as_ref()
            .and_then(|p| InstanceConfig::load(p).ok())
            .unwrap_or_default();

        // Override monitor_ids with all available from monitors.toml (source of truth)
        instance_config.monitor_ids = monitors_toml.available_ids();

        // Build runtime config from ground truth
        let config = Config::build(&monitors_toml, &instance_config);

        tracing::info!(
            "Richmon started: {} monitors from {:?}",
            config.items.len(),
            monitors_toml_path
        );

        // Create state
        let state = Rc::new(RefCell::new(AppState {
            config,
            config_path,
            instance_config,
            monitors_toml_path: monitors_toml_path.clone(),
            orientation: plugin.orientation(),
            size: plugin.size(),
            item_outputs: HashMap::new(),
            item_errors: HashMap::new(),
            post_states: HashMap::new(),
            active_workspace: crate::wnck::active_workspace_number(),
        }));

        // Create message channel
        let (tx, rx) = glib::MainContext::channel(glib::Priority::DEFAULT);

        // Create UI
        let widget = PanelWidget::new(&state.borrow());
        plugin.container.add(widget.container());
        plugin.add_action_widget(widget.container());

        // Enable widget tree introspection (query with: gtk-introspect richmon)
        gtk_introspection::enable(widget.container());

        // Show configure in menu
        plugin.menu_show_configure();
        plugin.menu_show_about();

        // Set up monitors.toml file watcher for live reload
        let monitors_toml_watcher = {
            use notify::{Config, RecommendedWatcher, RecursiveMode, Watcher};

            let tx_clone = tx.clone();
            let path = monitors_toml_path.clone();

            match RecommendedWatcher::new(
                move |res: notify::Result<notify::Event>| {
                    match &res {
                        Ok(event) => {
                            tracing::debug!(
                                kind = ?event.kind,
                                paths = ?event.paths,
                                "monitors.toml watcher received inotify event"
                            );

                            // Only trigger on modify/create events
                            if matches!(
                                event.kind,
                                notify::EventKind::Modify(_) | notify::EventKind::Create(_)
                            ) {
                                if event.paths.iter().any(|p| p.ends_with("monitors.toml")) {
                                    tracing::info!("monitors.toml changed - triggering reload");
                                    tx_clone.send(AppEvent::MonitorsTomlChanged).ok();
                                } else {
                                    tracing::debug!(
                                        paths = ?event.paths,
                                        "Event paths don't match monitors.toml - ignoring"
                                    );
                                }
                            } else {
                                tracing::debug!(
                                    kind = ?event.kind,
                                    "Non-modify/create event - ignoring"
                                );
                            }
                        }
                        Err(e) => {
                            tracing::warn!(error = %e, "monitors.toml watcher error");
                        }
                    }
                },
                Config::default(),
            ) {
                Ok(mut watcher) => {
                    if let Err(e) = watcher.watch(&path, RecursiveMode::NonRecursive) {
                        tracing::warn!("Failed to watch monitors.toml: {}", e);
                        None
                    } else {
                        tracing::info!("Watching monitors.toml for live reload: {:?}", path);
                        Some(watcher)
                    }
                }
                Err(e) => {
                    tracing::warn!("Failed to create monitors.toml watcher: {}", e);
                    None
                }
            }
        };

        // Create app
        let app = Rc::new(RefCell::new(App {
            plugin,
            state: state.clone(),
            widget,
            tx: tx.clone(),
            timer_id: Rc::new(RefCell::new(None)),
            file_watcher: None,   // Will be created in start_timers if needed
            stream_manager: None, // Will be created in start_timers if needed
            dbus_manager: None,   // Will be created in start_timers if needed
            monitors_toml_watcher,
        }));

        // Connect panel signals
        {
            let app_ref = app.clone();
            crate::wnck::connect_active_workspace_changed(move || {
                app_ref
                    .borrow()
                    .tx
                    .send(AppEvent::ActiveWorkspaceChanged)
                    .ok();
            });
        }
        {
            let app_ref = app.clone();
            app.borrow()
                .plugin
                .connect_orientation_changed(move |orientation| {
                    app_ref
                        .borrow()
                        .tx
                        .send(AppEvent::OrientationChanged(orientation))
                        .ok();
                });
        }
        {
            let app_ref = app.clone();
            app.borrow().plugin.connect_size_changed(move |size| {
                app_ref.borrow().tx.send(AppEvent::SizeChanged(size)).ok();
                true
            });
        }
        {
            let app_ref = app.clone();
            app.borrow().plugin.connect_configure_plugin(move || {
                app_ref.borrow().tx.send(AppEvent::Configure).ok();
            });
        }
        {
            let app_ref = app.clone();
            app.borrow().plugin.connect_save(move || {
                app_ref.borrow().tx.send(AppEvent::Save).ok();
            });
        }
        {
            let app_ref = app.clone();
            app.borrow().plugin.connect_free_data(move || {
                app_ref.borrow().tx.send(AppEvent::Free).ok();
            });
        }
        {
            let tx = tx.clone();
            app.borrow()
                .plugin
                .connect_remote_event(move |name, _value| {
                    if name == "refresh" {
                        tx.send(AppEvent::Refresh).ok();
                        return true;
                    }
                    false
                });
        }

        // Set up event handler
        // RestartTimers is handled specially at top level (needs Rc access for start_timers)
        {
            let app_ref = app.clone();
            rx.attach(None, move |event| {
                match event {
                    AppEvent::RestartTimers => {
                        tracing::info!("Restarting timers/watchers for new monitors");
                        // Clear existing managers - they'll be recreated by start_timers
                        {
                            let mut app = app_ref.borrow_mut();
                            app.file_watcher = None;
                            app.stream_manager = None;
                            app.dbus_manager = None;
                        }
                        App::start_timers(&app_ref);
                        app_ref.borrow().tx.send(AppEvent::InitialRender).ok();
                    }
                    _ => {
                        app_ref.borrow_mut().handle_event(event);
                    }
                }
                glib::ControlFlow::Continue
            });
        }

        // Start timers for all items
        App::start_timers(&app);

        // Initial render after start_timers has populated item_outputs
        // (post monitors now have their idle state in item_outputs)
        app.borrow().tx.send(AppEvent::InitialRender).ok();

        // Show everything
        app.borrow().plugin.container.show_all();
    }

    /// Handle an event
    #[tracing::instrument(skip(self))]
    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Poll { item_id } => {
                self.run_item(&item_id);
            }
            AppEvent::Refresh => {
                // Refresh all items
                let item_ids: Vec<String> = self
                    .state
                    .borrow()
                    .config
                    .items
                    .iter()
                    .map(|i| i.id.clone())
                    .collect();
                for id in item_ids {
                    self.run_item(&id);
                }
            }
            AppEvent::ItemOutput { item_id, output } => {
                let parsed = Parser::parse(&output);
                self.state
                    .borrow_mut()
                    .item_outputs
                    .insert(item_id.clone(), parsed);
                self.state.borrow_mut().item_errors.remove(&item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::ItemError { item_id, error } => {
                self.state
                    .borrow_mut()
                    .item_errors
                    .insert(item_id.clone(), error.clone());
                tracing::warn!(item_id = %item_id, error = %error, "Item execution error");
            }
            AppEvent::FileChanged(file_event) => {
                // File watcher detected a change - parse and update
                tracing::info!(
                    item_id = %file_event.item_id,
                    path = %file_event.path.display(),
                    bytes = file_event.contents.len(),
                    "FileChanged event received - updating display"
                );
                let parsed = Parser::parse(&file_event.contents);
                self.state
                    .borrow_mut()
                    .item_outputs
                    .insert(file_event.item_id.clone(), parsed);
                self.state
                    .borrow_mut()
                    .item_errors
                    .remove(&file_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::StreamData(stream_event) => {
                // Stream received a line - parse and update
                // Note: Each line is treated as a complete output update
                let parsed = Parser::parse(&stream_event.data);
                self.state
                    .borrow_mut()
                    .item_outputs
                    .insert(stream_event.item_id.clone(), parsed);
                self.state
                    .borrow_mut()
                    .item_errors
                    .remove(&stream_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::DbusSignal(dbus_event) => {
                // D-Bus signal received - parse and update
                let parsed = Parser::parse(&dbus_event.data);
                self.state
                    .borrow_mut()
                    .item_outputs
                    .insert(dbus_event.item_id.clone(), parsed);
                self.state
                    .borrow_mut()
                    .item_errors
                    .remove(&dbus_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::PostSignal { item_id, payload } => {
                self.handle_post_signal(&item_id, payload);
            }
            AppEvent::PostBlinkTimeout { item_id } => {
                self.handle_post_timeout(&item_id);
            }
            AppEvent::PostFadeTick { item_id } => {
                self.handle_fade_tick(&item_id);
            }
            AppEvent::MonitorsTomlChanged => {
                self.handle_monitors_toml_changed();
            }
            AppEvent::RestartTimers => {
                // Handled at top level in event loop (needs Rc access)
                unreachable!("RestartTimers should be handled at top level");
            }
            AppEvent::InitialRender => {
                // Render initial state (post monitors are already in item_outputs from start_timers)
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::OrientationChanged(orientation) => {
                self.state.borrow_mut().orientation = orientation;
                self.widget.set_orientation(orientation);
            }
            AppEvent::ActiveWorkspaceChanged => {
                let active_workspace = crate::wnck::active_workspace_number();
                tracing::info!(
                    active_workspace,
                    "Active workspace changed - refreshing highlight-bg semantics"
                );
                self.state.borrow_mut().active_workspace = active_workspace;

                let post_ids: Vec<_> = self.state.borrow().post_states.keys().cloned().collect();
                for id in post_ids {
                    self.update_post_output(&id);
                }

                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::SizeChanged(size) => {
                self.state.borrow_mut().size = size;
                // Refresh font CSS to adapt to new panel size
                self.widget.apply_font_css(&self.state.borrow());
            }
            AppEvent::Configure => {
                self.show_config_dialog();
            }
            AppEvent::Save => {
                self.save_config();
            }
            AppEvent::Free => {
                self.cleanup();
            }
        }
    }

    /// Run/fetch data for a specific item based on its source type
    #[tracing::instrument(skip(self))]
    fn run_item(&self, item_id: &str) {
        let item = self
            .state
            .borrow()
            .config
            .items
            .iter()
            .find(|i| i.id == item_id)
            .cloned();

        let Some(item) = item else { return };
        let tx = self.tx.clone();
        let id = item_id.to_string();

        match item.source {
            DataSource::Command { command, .. } => {
                CommandRunner::spawn(&command, move |result| match result {
                    Ok(output) => {
                        tx.send(AppEvent::ItemOutput {
                            item_id: id,
                            output,
                        })
                        .ok();
                    }
                    Err(e) => {
                        tx.send(AppEvent::ItemError {
                            item_id: id,
                            error: e.to_string(),
                        })
                        .ok();
                    }
                });
            }
            DataSource::File { path, .. } => {
                // Read file contents
                match std::fs::read_to_string(&path) {
                    Ok(output) => {
                        tx.send(AppEvent::ItemOutput {
                            item_id: id,
                            output,
                        })
                        .ok();
                    }
                    Err(e) => {
                        tx.send(AppEvent::ItemError {
                            item_id: id,
                            error: e.to_string(),
                        })
                        .ok();
                    }
                }
            }
            DataSource::Socket { .. } | DataSource::Fifo { .. } => {
                // Socket/FIFO sources are streaming - they don't poll.
                // Data arrives via StreamManager and StreamData events.
                // This is only called on refresh, which doesn't make sense for streams.
            }
            DataSource::Dbus { .. } => {
                // D-Bus sources are event-driven - they don't poll.
                // Data arrives via DbusManager and DbusSignal events.
            }
            DataSource::Post { .. } => {
                // Post monitors are event-driven - they don't poll.
                // Data arrives via FIFO and PostSignal events.
            }
        }
    }

    /// Start timers for all command-based items and file watchers for File sources
    #[tracing::instrument(skip_all)]
    fn start_timers(app: &Rc<RefCell<App>>) {
        let items: Vec<_> = app.borrow().state.borrow().config.items.clone();

        // Check if we need to create a file watcher
        let has_file_sources = items
            .iter()
            .any(|item| matches!(item.source, DataSource::File { .. }));

        if has_file_sources {
            // Create a separate channel for file change events that converts to AppEvent
            let tx = app.borrow().tx.clone();
            let (file_tx, file_rx) = glib::MainContext::channel(glib::Priority::DEFAULT);

            // Connect file change channel to main event loop
            file_rx.attach(None, move |file_event| {
                tx.send(AppEvent::FileChanged(file_event)).ok();
                glib::ControlFlow::Continue
            });

            // Create file watcher manager
            match FileWatcherManager::new(file_tx) {
                Ok(watcher) => {
                    let watcher = Rc::new(watcher);
                    app.borrow_mut().file_watcher = Some(watcher.clone());

                    // Set up watches for all File sources
                    for item in &items {
                        if let DataSource::File { path, debounce_ms } = &item.source {
                            let path_buf = std::path::PathBuf::from(path);
                            if let Err(e) =
                                watcher.watch(path_buf.clone(), item.id.clone(), *debounce_ms)
                            {
                                eprintln!(
                                    "richmon: failed to watch {} for item {}: {}",
                                    path, item.id, e
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    eprintln!("richmon: failed to create file watcher: {}", e);
                }
            }
        }

        // Set up timers for Command sources
        for item in &items {
            if let DataSource::Command { interval_ms, .. } = &item.source {
                if *interval_ms == 0 {
                    continue;
                }

                let tx = app.borrow().tx.clone();
                let item_id = item.id.clone();

                // Initial poll
                tx.send(AppEvent::Poll {
                    item_id: item_id.clone(),
                })
                .ok();

                // Set up recurring timer
                glib::timeout_add_local(
                    std::time::Duration::from_millis(*interval_ms as u64),
                    move || {
                        tx.send(AppEvent::Poll {
                            item_id: item_id.clone(),
                        })
                        .ok();
                        glib::ControlFlow::Continue
                    },
                );
            }

            // Initial read for File sources (file watcher handles updates)
            if let DataSource::File { path, .. } = &item.source {
                let tx = app.borrow().tx.clone();
                let item_id = item.id.clone();
                tx.send(AppEvent::Poll { item_id }).ok();
            }
        }

        // Set up socket/FIFO stream readers
        let has_stream_sources = items.iter().any(|item| {
            matches!(
                item.source,
                DataSource::Socket { .. } | DataSource::Fifo { .. }
            )
        });

        if has_stream_sources {
            // Create a separate channel for stream events
            let tx = app.borrow().tx.clone();
            let (stream_tx, stream_rx) = glib::MainContext::channel(glib::Priority::DEFAULT);

            // Connect stream channel to main event loop
            stream_rx.attach(None, move |stream_event| {
                tx.send(AppEvent::StreamData(stream_event)).ok();
                glib::ControlFlow::Continue
            });

            // Create stream manager
            let manager = Rc::new(StreamManager::new(stream_tx));
            app.borrow_mut().stream_manager = Some(manager.clone());

            // Set up subscriptions for all Socket/FIFO sources
            for item in &items {
                match &item.source {
                    DataSource::Socket { path } => {
                        let path_buf = std::path::PathBuf::from(path);
                        if let Err(e) = manager.subscribe_socket(&path_buf, item.id.clone()) {
                            eprintln!(
                                "richmon: failed to subscribe to socket {} for item {}: {}",
                                path, item.id, e
                            );
                        }
                    }
                    DataSource::Fifo { path } => {
                        let path_buf = std::path::PathBuf::from(path);
                        if let Err(e) = manager.subscribe_fifo(&path_buf, item.id.clone()) {
                            eprintln!(
                                "richmon: failed to subscribe to FIFO {} for item {}: {}",
                                path, item.id, e
                            );
                        }
                    }
                    _ => {}
                }
            }
        }

        // Set up D-Bus signal subscriptions
        let has_dbus_sources = items
            .iter()
            .any(|item| matches!(item.source, DataSource::Dbus { .. }));

        if has_dbus_sources {
            // Create a separate channel for D-Bus events
            let tx = app.borrow().tx.clone();
            let (dbus_tx, dbus_rx) = glib::MainContext::channel(glib::Priority::DEFAULT);

            // Connect D-Bus channel to main event loop
            dbus_rx.attach(None, move |dbus_event| {
                tx.send(AppEvent::DbusSignal(dbus_event)).ok();
                glib::ControlFlow::Continue
            });

            // Create D-Bus manager
            let manager = Rc::new(DbusManager::new(dbus_tx));
            app.borrow_mut().dbus_manager = Some(manager.clone());

            // Set up subscriptions for all D-Bus sources
            for item in &items {
                if let DataSource::Dbus {
                    bus,
                    path,
                    interface,
                    signal,
                } = &item.source
                {
                    let spec = DbusSpec {
                        bus: bus.clone(),
                        path: path.clone(),
                        interface: interface.clone(),
                        signal: signal.clone(),
                        item_id: item.id.clone(),
                    };

                    if let Err(e) = manager.subscribe(spec) {
                        eprintln!(
                            "richmon: failed to subscribe to D-Bus signal {}:{} for item {}: {}",
                            interface, signal, item.id, e
                        );
                    }
                }
            }
        }

        // Set up Post monitor Unix sockets and initialize states
        for item in &items {
            if let DataSource::Post {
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
            } = &item.source
            {
                tracing::info!(
                    item_id = %item.id,
                    label = %label,
                    label_bytes = ?label.as_bytes(),
                    label_len = label.len(),
                    "Post monitor init"
                );
                let socket_path = format!("/tmp/richmon-post-{}.sock", channel);

                // Initialize PostState
                let post_state = PostState {
                    blink_state: PostBlinkState::Idle,
                    sub_indicators: HashMap::new(),
                    label: label.clone(),
                    icon: icon.clone(),
                    default_color: default_color.clone(),
                    idle_color: idle_color.clone(),
                    blink_on_ms: *blink_on_ms,
                    blink_off_ms: *blink_off_ms,
                    fade_in_ms: *fade_in_ms,
                    fade_out_ms: *fade_out_ms,
                    fade_steps: *fade_steps,
                    allow_caller_timing: *allow_caller_timing,
                    timer_id: None,
                };

                app.borrow()
                    .state
                    .borrow_mut()
                    .post_states
                    .insert(item.id.clone(), post_state);

                // Initialize output with idle state
                {
                    let text = format!("<span foreground=\"{}\">{}</span>", idle_color, label);

                    let output = ParsedOutput {
                        text: Some(text),
                        icon: icon.clone(),
                        ..Default::default()
                    };
                    app.borrow()
                        .state
                        .borrow_mut()
                        .item_outputs
                        .insert(item.id.clone(), output);
                }

                // Remove stale socket file if it exists
                let _ = std::fs::remove_file(&socket_path);

                // Bind Unix datagram socket
                let socket = match std::os::unix::net::UnixDatagram::bind(&socket_path) {
                    Ok(s) => s,
                    Err(e) => {
                        tracing::error!("Failed to bind socket {}: {}", socket_path, e);
                        continue;
                    }
                };

                // Spawn reader thread for the socket
                let tx = app.borrow().tx.clone();
                let item_id = item.id.clone();
                let socket_path_clone = socket_path.clone();

                std::thread::spawn(move || {
                    // Buffer size for manifest payloads (JSON with multiple indicators)
                    let mut buf = [0u8; 4096];

                    loop {
                        match socket.recv(&mut buf) {
                            Ok(len) => {
                                let data = match std::str::from_utf8(&buf[..len]) {
                                    Ok(s) => s.trim(),
                                    Err(_) => continue,
                                };

                                // Parse payload - auto-detects legacy vs manifest format
                                // Legacy: "#ff6600" or "#ff6600;fade_out=400"
                                // Manifest: {"session-id": "#ff6600", ...}
                                let payload = SignalPayload::parse(data);

                                tracing::info!(
                                    "Post signal received: {} ({:?})",
                                    item_id,
                                    match &payload {
                                        SignalPayload::Single { color, .. } =>
                                            format!("single: {:?}", color),
                                        SignalPayload::Manifest(m) =>
                                            format!("manifest: {} indicators", m.indicators.len()),
                                        SignalPayload::Event(e) => format!("event: {:?}", e),
                                    }
                                );

                                if tx
                                    .send(AppEvent::PostSignal {
                                        item_id: item_id.clone(),
                                        payload,
                                    })
                                    .is_err()
                                {
                                    // Channel closed, exit thread
                                    return;
                                }
                            }
                            Err(e) => {
                                tracing::warn!(
                                    "Error reading from socket {}: {}",
                                    socket_path_clone,
                                    e
                                );
                                // Socket error - sleep briefly and continue
                                std::thread::sleep(std::time::Duration::from_millis(100));
                            }
                        }
                    }
                });

                tracing::info!("Post monitor '{}' listening on {}", item.id, socket_path);
            }
        }
    }

    /// Stop all timers (simplified - just clears the legacy timer)
    #[tracing::instrument(skip(self))]
    fn stop_timer(&self) {
        if let Some(id) = self.timer_id.borrow_mut().take() {
            id.remove();
        }
    }

    /// Show configuration dialog
    ///
    /// Dialog allows selecting which monitors from monitors.toml to display.
    /// Instance config stores only monitor IDs, not the definitions.
    #[tracing::instrument(skip(self))]
    fn show_config_dialog(&mut self) {
        use crate::ui::{ConfigDialog, DialogResult};

        // Get the toplevel window for the dialog parent
        let toplevel = self
            .plugin
            .container
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());

        let parent_window = match toplevel {
            Some(window) => window,
            None => {
                eprintln!("richmon: could not find parent window for dialog");
                return;
            }
        };

        // Load fresh monitors.toml to show available monitors
        let monitors_toml = match MonitorsToml::load() {
            Ok(toml) => toml,
            Err(e) => {
                eprintln!("richmon: failed to load monitors.toml: {}", e);
                return;
            }
        };

        // Show the config dialog with available monitors and current selection
        let instance_config = self.state.borrow().instance_config.clone();
        let result = ConfigDialog::run(&parent_window, &monitors_toml, &instance_config);

        match result {
            DialogResult::Save(new_instance_config) => {
                // Rebuild runtime config from monitors.toml + new instance config
                let new_config = Config::build(&monitors_toml, &new_instance_config);

                // Update state
                {
                    let mut state = self.state.borrow_mut();
                    state.config = new_config;
                    state.instance_config = new_instance_config.clone();
                    // Clear old outputs
                    state.item_outputs.clear();
                    state.item_errors.clear();
                }

                // Persist instance config to disk
                if let Some(ref path) = self.state.borrow().config_path {
                    if let Err(e) = new_instance_config.save(path) {
                        eprintln!("richmon: failed to save instance config: {}", e);
                    }
                }

                // Restart timers with new configuration
                self.stop_timer();

                // Rebuild UI with new config
                self.widget.render_all(&self.state.borrow());

                // Note: We'd need to restart timers here, but that requires
                // access to the app Rc which we don't have in this context.
                // In a production implementation, we'd emit an event to restart.
                eprintln!("richmon: config saved - restart plugin to apply changes");
            }
            DialogResult::Cancel => {
                // User cancelled, do nothing
            }
        }
    }

    /// Save configuration (instance config only - ground truth is external)
    #[tracing::instrument(skip(self))]
    fn save_config(&self) {
        let state = self.state.borrow();
        if let Some(ref path) = state.config_path {
            if let Err(e) = state.instance_config.save(path) {
                tracing::error!(path = %path.display(), error = %e, "Failed to save instance config");
            }
        }
    }

    /// Handle monitors.toml change (ground truth live reload)
    ///
    /// Reloads monitors.toml and rebuilds the runtime config. monitors.toml is the
    /// complete source of truth - all monitors defined there will be displayed.
    /// New monitors are picked up automatically without panel restart.
    #[tracing::instrument(skip(self))]
    fn handle_monitors_toml_changed(&mut self) {
        tracing::info!("monitors.toml changed - reloading");

        // Reload monitors.toml
        let monitors_toml = match MonitorsToml::load() {
            Ok(toml) => toml,
            Err(e) => {
                tracing::error!("Failed to reload monitors.toml: {}", e);
                return;
            }
        };

        // monitors.toml is the complete source of truth - use ALL available monitors
        // This allows adding new monitors without panel restart
        let available_ids = monitors_toml.available_ids();
        let old_count = self.state.borrow().instance_config.monitor_ids.len();
        let new_count = available_ids.len();
        let monitors_changed = old_count != new_count;

        tracing::debug!(
            "Monitor IDs: {} -> {} (changed: {})",
            old_count,
            new_count,
            monitors_changed
        );

        // Update instance config to include all monitors from toml
        let mut instance_config = self.state.borrow().instance_config.clone();
        instance_config.monitor_ids = available_ids;

        // Rebuild runtime config with updated instance config
        let new_config = Config::build(&monitors_toml, &instance_config);

        tracing::info!(
            "Reloaded {} monitors from monitors.toml",
            new_config.items.len()
        );

        // Update state with new config and instance config
        {
            let mut state = self.state.borrow_mut();
            state.instance_config = instance_config;
            state.config = new_config;
            // Clear outputs - they'll be refreshed below for post monitors
            state.item_outputs.clear();
            state.item_errors.clear();
            // NOTE: Don't clear post_states here - they hold socket connections
            // Only clear when restarting timers (which recreates them)
        }

        // If monitor count changed, restart timers to create new sockets/watchers
        // Otherwise just re-render (timer restart is handled at top level with Rc access)
        if monitors_changed {
            tracing::info!("Monitor count changed - triggering timer restart");
            // Clear post_states only when restarting (they'll be recreated)
            self.state.borrow_mut().post_states.clear();
            self.tx.send(AppEvent::RestartTimers).ok();
        } else {
            // Visual changes only - update post_state labels from new config
            // Keep existing states (socket connections, blink state, etc.)
            // Collect updates first, then apply (avoids borrow conflicts)
            let updates: Vec<_> = {
                let state = self.state.borrow();
                state
                    .config
                    .items
                    .iter()
                    .filter_map(|item| {
                        if let crate::config::DataSource::Post {
                            label, idle_color, ..
                        } = &item.source
                        {
                            Some((item.id.clone(), label.clone(), idle_color.clone()))
                        } else {
                            None
                        }
                    })
                    .collect()
            };
            {
                let mut state = self.state.borrow_mut();
                for (id, label, idle_color) in updates {
                    if let Some(post_state) = state.post_states.get_mut(&id) {
                        post_state.label = label;
                        post_state.idle_color = idle_color.clone();
                        post_state.default_color = idle_color;
                    }
                }
            }

            // Regenerate outputs for all post monitors from their current state
            // (item_outputs was cleared above, need to repopulate before render)
            let post_ids: Vec<_> = self.state.borrow().post_states.keys().cloned().collect();
            for id in post_ids {
                self.update_post_output(&id);
            }

            self.widget.render_all(&self.state.borrow());
            tracing::info!("monitors.toml reload complete (visual only)");
        }
    }

    /// Get current time in milliseconds (monotonic)
    #[tracing::instrument]
    fn now_ms() -> u64 {
        (glib::monotonic_time() / 1000) as u64
    }

    /// Start a recurring fade animation timer (~16ms for 60fps)
    #[tracing::instrument(skip(self, post_state))]
    fn start_fade_timer(&self, item_id: &str, post_state: &mut PostState) {
        let tx = self.tx.clone();
        let id = item_id.to_string();
        let interval_ms = if post_state.fade_steps > 0 {
            // Calculate interval from fade duration and steps
            let fade_duration = match &post_state.blink_state {
                PostBlinkState::FadingIn { .. } => post_state.fade_in_ms,
                PostBlinkState::FadingOut { .. } => post_state.fade_out_ms,
                _ => 16, // fallback
            };
            (fade_duration / post_state.fade_steps).max(16) // min 16ms (~60fps)
        } else {
            16
        };

        post_state.timer_id = Some(glib::timeout_add_local(
            std::time::Duration::from_millis(interval_ms as u64),
            move || {
                tx.send(AppEvent::PostFadeTick {
                    item_id: id.clone(),
                })
                .ok();
                glib::ControlFlow::Continue
            },
        ));
    }

    /// Handle post signal - supports both legacy single-color and manifest payloads
    ///
    /// Legacy mode: Single blink with optional fade timing
    /// Manifest mode: Multiple indicators, each with its own color/state
    ///
    /// State transitions (with fade):
    /// - IDLE --[signal]--> FADING_IN (if fade_in_ms > 0) or BLINK_ON (instant)
    /// - FADING_IN --[complete]--> BLINK_ON
    /// - BLINK_ON --[timeout]--> FADING_OUT (if fade_out_ms > 0) or IDLE (instant)
    /// - FADING_OUT --[complete]--> IDLE
    /// - BLINK_ON --[signal]--> BLINK_OFF_BUFFER (double-tap juice)
    #[tracing::instrument(skip(self))]
    fn handle_post_signal(&mut self, item_id: &str, payload: SignalPayload) {
        match payload {
            SignalPayload::Single { color, overrides } => {
                self.handle_post_signal_legacy(item_id, color, overrides);
            }
            SignalPayload::Manifest(manifest) => {
                self.handle_post_signal_manifest(item_id, manifest);
            }
            SignalPayload::Event(event) => {
                self.handle_post_signal_event(item_id, event);
            }
        }
    }

    /// Handle indicator event - incremental update (Set/Remove/Clear)
    /// Unlike manifest, events are deltas that accumulate in sub_indicators
    fn handle_post_signal_event(&mut self, item_id: &str, event: IndicatorEvent) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            tracing::warn!("Post event for unknown item: {}", item_id);
            return;
        };

        match event {
            IndicatorEvent::Set {
                id,
                color,
                workspace,
                x_pos,
                ring_intensity,
                ring_color,
                has_outline,
                scale,
            } => {
                tracing::debug!(
                    "Event::Set {{ {}, {}, ws:{}, x:{:?}, ring:{:.2}, ring_color:{:?} }}",
                    id,
                    color,
                    workspace,
                    x_pos,
                    ring_intensity,
                    ring_color
                );
                // Update or insert sub-indicator
                let sub = post_state
                    .sub_indicators
                    .entry(id.clone())
                    .or_insert_with(|| SubIndicator {
                        id: id.clone(),
                        blink_state: PostBlinkState::Idle,
                        color: color.clone(),
                        fade_in_ms: None,
                        fade_out_ms: None,
                        blink_on_ms: None,
                        workspace: Some(workspace as i32),
                        x_pos,
                        ring_intensity,
                        ring_color: ring_color.clone(),
                        has_outline,
                        scale,
                        timer_id: None,
                    });
                sub.color = color.clone();
                sub.workspace = Some(workspace as i32);
                sub.x_pos = x_pos;
                sub.ring_intensity = ring_intensity;
                sub.ring_color = ring_color;
                sub.has_outline = has_outline;
                sub.scale = scale;
                // Set to BLINK_ON to show the indicator
                sub.blink_state = PostBlinkState::BlinkOn {
                    color,
                    effective_fade_out_ms: post_state.fade_out_ms,
                };
            }
            IndicatorEvent::Remove { id } => {
                tracing::debug!("Event::Remove {{ {} }}", id);
                // Cancel timer if running and remove indicator
                if let Some(mut sub) = post_state.sub_indicators.remove(&id) {
                    if let Some(timer_id) = sub.timer_id.take() {
                        timer_id.remove();
                    }
                }
            }
            IndicatorEvent::Clear => {
                tracing::debug!("Event::Clear");
                // Cancel all timers and clear indicators
                for (_, mut sub) in post_state.sub_indicators.drain() {
                    if let Some(timer_id) = sub.timer_id.take() {
                        timer_id.remove();
                    }
                }
            }
        }

        // Update output and trigger redraw
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Handle manifest payload - update sub-indicators to match provider state
    /// Manifest is authoritative: indicators not in manifest are removed
    fn handle_post_signal_manifest(&mut self, item_id: &str, manifest: Manifest) {
        tracing::debug!(
            "Post manifest: {} ({} indicators)",
            item_id,
            manifest.indicators.len()
        );

        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            tracing::warn!("Post manifest for unknown item: {}", item_id);
            return;
        };

        // Cancel timers for indicators being removed
        let current_ids: std::collections::HashSet<_> =
            post_state.sub_indicators.keys().cloned().collect();
        let new_ids: std::collections::HashSet<_> = manifest.indicators.keys().cloned().collect();

        for removed_id in current_ids.difference(&new_ids) {
            if let Some(sub) = post_state.sub_indicators.get_mut(removed_id) {
                if let Some(timer_id) = sub.timer_id.take() {
                    timer_id.remove();
                }
            }
        }

        // Remove indicators not in manifest
        post_state
            .sub_indicators
            .retain(|k, _| manifest.indicators.contains_key(k));

        // Update or create indicators from manifest
        for (sub_id, entry) in manifest.indicators {
            if let Some(sub) = post_state.sub_indicators.get_mut(&sub_id) {
                // Update existing - color from manifest is authoritative
                sub.color = entry.color.clone();
                // Always update workspace (session may have moved)
                sub.workspace = entry.workspace;
            } else {
                // New indicator
                let sub = SubIndicator {
                    id: sub_id.clone(),
                    blink_state: PostBlinkState::Idle,
                    color: entry.color.clone(),
                    fade_in_ms: entry.fade_in_ms,
                    fade_out_ms: entry.fade_out_ms,
                    blink_on_ms: entry.blink_on_ms,
                    workspace: entry.workspace,
                    x_pos: None, // Manifest mode doesn't provide x_pos
                    ring_intensity: 0.0,
                    ring_color: None,
                    has_outline: false,
                    scale: 1.0,
                    timer_id: None,
                };
                post_state.sub_indicators.insert(sub_id.clone(), sub);
            }
        }

        // Update rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Handle legacy single-color signal
    fn handle_post_signal_legacy(
        &mut self,
        item_id: &str,
        color: Option<String>,
        overrides: SignalOverrides,
    ) {
        tracing::debug!(
            "Post signal: {} color={:?} overrides={:?}",
            item_id,
            color,
            overrides
        );
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            tracing::warn!("Post signal for unknown item: {}", item_id);
            return;
        };

        // Clear sub-indicators when using legacy mode (they're mutually exclusive)
        post_state.sub_indicators.clear();

        // Determine color to use (fall back to resolved default_color)
        let blink_color = color.unwrap_or_else(|| post_state.default_color.clone());

        // Apply caller overrides if allowed (timing is per-signal, not persistent)
        let effective_fade_in = if post_state.allow_caller_timing {
            overrides.fade_in_ms.unwrap_or(post_state.fade_in_ms)
        } else {
            post_state.fade_in_ms
        };
        let effective_fade_out = if post_state.allow_caller_timing {
            overrides.fade_out_ms.unwrap_or(post_state.fade_out_ms)
        } else {
            post_state.fade_out_ms
        };
        let effective_blink_on = if post_state.allow_caller_timing {
            overrides.blink_on_ms.unwrap_or(post_state.blink_on_ms)
        } else {
            post_state.blink_on_ms
        };

        tracing::debug!(
            "Post blink: {} -> {} (state: {:?}, fade_in={}ms)",
            item_id,
            blink_color,
            post_state.blink_state,
            effective_fade_in
        );

        // Cancel any existing timer
        if let Some(timer_id) = post_state.timer_id.take() {
            timer_id.remove();
        }

        match &post_state.blink_state {
            PostBlinkState::Idle | PostBlinkState::FadingOut { .. } => {
                // Start fade in (or instant if fade_in_ms == 0)
                if effective_fade_in > 0 {
                    post_state.blink_state = PostBlinkState::FadingIn {
                        target_color: blink_color,
                        progress: 0.0,
                        start_time_ms: Self::now_ms(),
                    };
                    self.start_fade_timer(item_id, post_state);
                } else {
                    // Instant on - go straight to BlinkOn
                    post_state.blink_state = PostBlinkState::BlinkOn {
                        color: blink_color,
                        effective_fade_out_ms: effective_fade_out,
                    };
                    let duration = effective_blink_on;
                    let tx = self.tx.clone();
                    let id = item_id.to_string();
                    post_state.timer_id = Some(glib::timeout_add_local_once(
                        std::time::Duration::from_millis(duration as u64),
                        move || {
                            tx.send(AppEvent::PostBlinkTimeout { item_id: id }).ok();
                        },
                    ));
                }
            }
            PostBlinkState::FadingIn { .. } => {
                // Already fading in - restart with new target color
                post_state.blink_state = PostBlinkState::FadingIn {
                    target_color: blink_color,
                    progress: 0.0,
                    start_time_ms: Self::now_ms(),
                };
                self.start_fade_timer(item_id, post_state);
            }
            PostBlinkState::BlinkOn { .. } => {
                // Double-tap juice: transition to BLINK_OFF_BUFFER
                post_state.blink_state = PostBlinkState::BlinkOffBuffer {
                    pending_color: blink_color,
                };
                let duration = post_state.blink_off_ms;
                let tx = self.tx.clone();
                let id = item_id.to_string();
                post_state.timer_id = Some(glib::timeout_add_local_once(
                    std::time::Duration::from_millis(duration as u64),
                    move || {
                        tx.send(AppEvent::PostBlinkTimeout { item_id: id }).ok();
                    },
                ));
            }
            PostBlinkState::BlinkOffBuffer { .. } => {
                // Already in buffer, just update the pending color
                post_state.blink_state = PostBlinkState::BlinkOffBuffer {
                    pending_color: blink_color,
                };
                // Timer continues running
            }
        }

        // Update the rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Handle fade animation tick - update progress and check for completion
    #[tracing::instrument(skip(self))]
    fn handle_fade_tick(&mut self, item_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            return;
        };

        let now = Self::now_ms();

        match &post_state.blink_state {
            PostBlinkState::FadingIn {
                target_color,
                start_time_ms,
                ..
            } => {
                let elapsed = now.saturating_sub(*start_time_ms);
                let progress = if post_state.fade_in_ms > 0 {
                    (elapsed as f32 / post_state.fade_in_ms as f32).min(1.0)
                } else {
                    1.0
                };

                if progress >= 1.0 {
                    // Fade in complete - transition to BlinkOn
                    // Use default fade_out_ms (caller overrides only available at signal time)
                    if let Some(timer_id) = post_state.timer_id.take() {
                        timer_id.remove();
                    }
                    let color = target_color.clone();
                    post_state.blink_state = PostBlinkState::BlinkOn {
                        color,
                        effective_fade_out_ms: post_state.fade_out_ms,
                    };

                    // Start blink_on timeout
                    let duration = post_state.blink_on_ms;
                    let tx = self.tx.clone();
                    let id = item_id.to_string();
                    post_state.timer_id = Some(glib::timeout_add_local_once(
                        std::time::Duration::from_millis(duration as u64),
                        move || {
                            tx.send(AppEvent::PostBlinkTimeout { item_id: id }).ok();
                        },
                    ));
                } else {
                    // Update progress
                    let target = target_color.clone();
                    let start = *start_time_ms;
                    post_state.blink_state = PostBlinkState::FadingIn {
                        target_color: target,
                        progress,
                        start_time_ms: start,
                    };
                }
            }
            PostBlinkState::FadingOut {
                from_color,
                start_time_ms,
                ..
            } => {
                let elapsed = now.saturating_sub(*start_time_ms);
                let progress = if post_state.fade_out_ms > 0 {
                    (elapsed as f32 / post_state.fade_out_ms as f32).min(1.0)
                } else {
                    1.0
                };

                if progress >= 1.0 {
                    // Fade out complete - transition to Idle
                    if let Some(timer_id) = post_state.timer_id.take() {
                        timer_id.remove();
                    }
                    post_state.blink_state = PostBlinkState::Idle;
                } else {
                    // Update progress
                    let from = from_color.clone();
                    let start = *start_time_ms;
                    post_state.blink_state = PostBlinkState::FadingOut {
                        from_color: from,
                        progress,
                        start_time_ms: start,
                    };
                }
            }
            _ => {
                // Not in a fade state - stop timer
                if let Some(timer_id) = post_state.timer_id.take() {
                    timer_id.remove();
                }
                return;
            }
        }

        // Update the rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Handle post blink timeout (blink_on duration complete)
    #[tracing::instrument(skip(self))]
    fn handle_post_timeout(&mut self, item_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            return;
        };

        post_state.timer_id = None;

        match &post_state.blink_state {
            PostBlinkState::BlinkOn {
                color,
                effective_fade_out_ms,
            } => {
                // Timeout from BLINK_ON -> start fade out (or instant to IDLE)
                // Use the effective_fade_out_ms stored from the signal (may include caller override)
                if *effective_fade_out_ms > 0 {
                    let from = color.clone();
                    post_state.blink_state = PostBlinkState::FadingOut {
                        from_color: from,
                        progress: 0.0,
                        start_time_ms: Self::now_ms(),
                    };
                    self.start_fade_timer(item_id, post_state);
                } else {
                    post_state.blink_state = PostBlinkState::Idle;
                }
            }
            PostBlinkState::BlinkOffBuffer { pending_color } => {
                // Timeout from BLINK_OFF_BUFFER -> start fade in or instant BlinkOn
                let color = pending_color.clone();
                if post_state.fade_in_ms > 0 {
                    post_state.blink_state = PostBlinkState::FadingIn {
                        target_color: color,
                        progress: 0.0,
                        start_time_ms: Self::now_ms(),
                    };
                    self.start_fade_timer(item_id, post_state);
                } else {
                    // No fade - use default fade_out_ms for the BlinkOn state
                    post_state.blink_state = PostBlinkState::BlinkOn {
                        color,
                        effective_fade_out_ms: post_state.fade_out_ms,
                    };
                    let duration = post_state.blink_on_ms;
                    let tx = self.tx.clone();
                    let id = item_id.to_string();
                    post_state.timer_id = Some(glib::timeout_add_local_once(
                        std::time::Duration::from_millis(duration as u64),
                        move || {
                            tx.send(AppEvent::PostBlinkTimeout { item_id: id }).ok();
                        },
                    ));
                }
            }
            _ => {
                // Other states - shouldn't happen, safe to ignore
            }
        }

        // Update the rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Update ParsedOutput for a post monitor based on its current blink state
    ///
    /// Supports two rendering modes:
    /// - Multi-indicator mode: When sub_indicators is populated, renders one icon per indicator
    /// - Legacy mode: Single indicator with full blink/fade state machine
    #[tracing::instrument(skip(self))]
    fn update_post_output(&self, item_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get(item_id) else {
            tracing::warn!("update_post_output: unknown item {}", item_id);
            return;
        };
        let active_workspace = state.active_workspace;

        // Multi-indicator mode: each sub-indicator becomes its own label widget
        // Provider sends full state snapshot via manifest, we display it as-is
        // Using separate labels avoids ink_rect overlap issues with Nerd Font icons
        // (logical_rect is narrower than ink_rect, causing overlap when concatenated)
        if !post_state.sub_indicators.is_empty() {
            let mut texts = Vec::new();

            // Collect indicators with workspace info for sorting
            let mut indicators: Vec<_> = post_state.sub_indicators.values().collect();

            // Sort by workspace first (None workspaces at end), then by x_pos, then by numeric ID
            // IDs are like "k5", "k10" - extract numeric part for fallback ordering
            let extract_num = |id: &str| -> u64 {
                id.trim_start_matches(|c: char| !c.is_ascii_digit())
                    .parse()
                    .unwrap_or(0)
            };
            indicators.sort_by(|a, b| {
                // First sort by workspace
                let ws_cmp = match (a.workspace, b.workspace) {
                    (Some(wa), Some(wb)) => wa.cmp(&wb),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => std::cmp::Ordering::Equal,
                };
                if ws_cmp != std::cmp::Ordering::Equal {
                    return ws_cmp;
                }
                // Within workspace, sort by x_pos if available, fallback to numeric ID
                match (a.x_pos, b.x_pos) {
                    (Some(xa), Some(xb)) => xa.cmp(&xb),
                    (Some(_), None) => std::cmp::Ordering::Less,
                    (None, Some(_)) => std::cmp::Ordering::Greater,
                    (None, None) => extract_num(&a.id).cmp(&extract_num(&b.id)),
                }
            });

            // Log sorted order for debugging
            let order: Vec<_> = indicators
                .iter()
                .map(|i| format!("{}:ws{}:x{:?}", i.id, i.workspace.unwrap_or(-1), i.x_pos))
                .collect();
            tracing::debug!("Indicator order: {:?}", order);

            // Track previous workspace to insert spacing between groups
            let mut prev_workspace: Option<i32> = None;

            // Build both texts (Pango) and cairo_dots for rendering
            // Cairo dots are used when any indicator has ring_intensity > 0 or has_outline
            let mut cairo_dots = Vec::new();

            for sub in &indicators {
                // Add empty marker for workspace boundary (rendered as spacing in panel_widget)
                if let Some(prev) = prev_workspace {
                    if sub.workspace.map(|w| w != prev).unwrap_or(true) {
                        // Workspace changed - insert boundary marker
                        // Empty string signals panel_widget to add extra spacing
                        texts.push(String::new());
                    }
                }
                prev_workspace = sub.workspace.or(prev_workspace);

                // Each indicator becomes its own label with its current color
                // Color comes from manifest - provider controls what's active
                texts.push(format!(
                    "<span foreground=\"{}\">{}</span>",
                    sub.color, post_state.label
                ));

                // Build cairo dot with visual properties
                cairo_dots.push(crate::output::CairoDot {
                    color: sub.color.clone(),
                    ring_intensity: sub.ring_intensity,
                    ring_color: sub.ring_color.clone(),
                    has_outline: sub.has_outline,
                    scale: sub.scale,
                    workspace: sub.workspace,
                    highlight_bg: sub.workspace.is_some() && sub.workspace == active_workspace,
                });
            }

            tracing::debug!(
                "update_post_output [{}]: multi-indicator mode ({} indicators, {} texts, {} cairo_dots)",
                item_id,
                post_state.sub_indicators.len(),
                texts.len(),
                cairo_dots.len()
            );

            let output = ParsedOutput {
                texts,
                cairo_dots,
                icon: post_state.icon.clone(),
                ..Default::default()
            };
            state.item_outputs.insert(item_id.to_string(), output);
            return;
        }

        // Legacy single-indicator mode with full blink/fade state machine
        let (state_name, color) = match &post_state.blink_state {
            PostBlinkState::Idle => ("idle", post_state.idle_color.clone()),
            PostBlinkState::FadingIn {
                target_color,
                progress,
                ..
            } => {
                // Interpolate from idle to target
                (
                    "fading_in",
                    lerp_color(&post_state.idle_color, target_color, *progress),
                )
            }
            PostBlinkState::BlinkOn { color, .. } => ("blink_on", color.clone()),
            PostBlinkState::FadingOut {
                from_color,
                progress,
                ..
            } => {
                // Interpolate from active to idle
                (
                    "fading_out",
                    lerp_color(from_color, &post_state.idle_color, *progress),
                )
            }
            PostBlinkState::BlinkOffBuffer { .. } => ("off_buffer", post_state.idle_color.clone()),
        };

        tracing::trace!(
            "update_post_output [{}]: state={} color={}",
            item_id,
            state_name,
            color
        );

        // Build pango markup with color
        let text = format!("<span foreground=\"{}\">{}</span>", color, post_state.label);

        let output = ParsedOutput {
            text: Some(text),
            icon: post_state.icon.clone(),
            ..Default::default()
        };

        state.item_outputs.insert(item_id.to_string(), output);
    }

    /// Cleanup before exit
    #[tracing::instrument(skip(self))]
    fn cleanup(&mut self) {
        self.stop_timer();
        self.save_config();
    }
}
