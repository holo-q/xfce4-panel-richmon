//! Application state machine
//!
//! Elm-inspired architecture with centralized state and message passing.

use gtk::prelude::*;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use crate::xfce::XfcePanelPlugin;
use crate::config::{Config, DataSource};
use crate::ui::PanelWidget;
use crate::exec::{CommandRunner, DbusEvent, DbusManager, DbusSpec, FileChangeEvent, FileWatcherManager, StreamEvent, StreamManager};
use crate::output::{Parser, ParsedOutput};

/// Post monitor blink state machine
///
/// State transitions:
/// - IDLE --[signal]--> BLINK_ON (start timer)
/// - BLINK_ON --[timeout]--> IDLE
/// - BLINK_ON --[signal]--> BLINK_OFF_BUFFER (double-tap juice: brief off before new blink)
/// - BLINK_OFF_BUFFER --[timeout]--> BLINK_ON
#[derive(Debug, Clone, PartialEq)]
pub enum PostBlinkState {
    /// Idle - showing dim/idle color
    Idle,
    /// Blink on - showing active color
    BlinkOn { color: String },
    /// Brief off buffer between rapid signals (double-tap juice)
    BlinkOffBuffer { pending_color: String },
}

/// Post monitor state
#[derive(Debug)]
pub struct PostState {
    pub blink_state: PostBlinkState,
    pub label: String,
    pub icon: Option<String>,
    pub default_color: String,
    pub idle_color: String,
    pub blink_on_ms: u32,
    pub blink_off_ms: u32,
    /// Active timer source ID (if any)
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
    /// Post monitor signal received (color can be empty for default)
    PostSignal { item_id: String, color: Option<String> },
    /// Post blink timer expired
    PostBlinkTimeout { item_id: String },
    /// Manual refresh requested (via remote-event)
    Refresh,
    /// Panel orientation changed
    OrientationChanged(gtk::Orientation),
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
    pub config: Config,
    pub config_path: Option<std::path::PathBuf>,
    pub orientation: gtk::Orientation,
    pub size: i32,
    /// Parsed output per item (keyed by item id)
    pub item_outputs: HashMap<String, ParsedOutput>,
    /// Last error per item
    pub item_errors: HashMap<String, String>,
    /// Post monitor states (keyed by item id)
    pub post_states: HashMap<String, PostState>,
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
}

impl App {
    /// Start the application
    pub fn start(plugin: XfcePanelPlugin) {
        // Load config
        let config_path = plugin.config_path();
        let config = config_path
            .as_ref()
            .and_then(|p| Config::load(p).ok())
            .unwrap_or_default();

        // Create state
        let state = Rc::new(RefCell::new(AppState {
            config,
            config_path,
            orientation: plugin.orientation(),
            size: plugin.size(),
            item_outputs: HashMap::new(),
            item_errors: HashMap::new(),
            post_states: HashMap::new(),
        }));

        // Create message channel
        let (tx, rx) = glib::MainContext::channel(glib::Priority::DEFAULT);

        // Create UI
        let widget = PanelWidget::new(&state.borrow());
        plugin.container.add(widget.container());
        plugin.add_action_widget(widget.container());

        // Show configure in menu
        plugin.menu_show_configure();
        plugin.menu_show_about();

        // Create app
        let app = Rc::new(RefCell::new(App {
            plugin,
            state: state.clone(),
            widget,
            tx: tx.clone(),
            timer_id: Rc::new(RefCell::new(None)),
            file_watcher: None, // Will be created in start_timers if needed
            stream_manager: None, // Will be created in start_timers if needed
            dbus_manager: None, // Will be created in start_timers if needed
        }));

        // Connect panel signals
        {
            let app_ref = app.clone();
            app.borrow().plugin.connect_orientation_changed(move |orientation| {
                app_ref.borrow().tx.send(AppEvent::OrientationChanged(orientation)).ok();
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
            app.borrow().plugin.connect_remote_event(move |name, _value| {
                if name == "refresh" {
                    tx.send(AppEvent::Refresh).ok();
                    return true;
                }
                false
            });
        }

        // Set up event handler
        {
            let app_ref = app.clone();
            rx.attach(None, move |event| {
                app_ref.borrow_mut().handle_event(event);
                glib::ControlFlow::Continue
            });
        }

        // Start timers for all items
        App::start_timers(&app);

        // Show everything
        app.borrow().plugin.container.show_all();
    }

    /// Handle an event
    fn handle_event(&mut self, event: AppEvent) {
        match event {
            AppEvent::Poll { item_id } => {
                self.run_item(&item_id);
            }
            AppEvent::Refresh => {
                // Refresh all items
                let item_ids: Vec<String> = self.state.borrow().config.items
                    .iter()
                    .map(|i| i.id.clone())
                    .collect();
                for id in item_ids {
                    self.run_item(&id);
                }
            }
            AppEvent::ItemOutput { item_id, output } => {
                let parsed = Parser::parse(&output);
                self.state.borrow_mut().item_outputs.insert(item_id.clone(), parsed);
                self.state.borrow_mut().item_errors.remove(&item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::ItemError { item_id, error } => {
                self.state.borrow_mut().item_errors.insert(item_id.clone(), error.clone());
                eprintln!("richmon: item {} error: {}", item_id, error);
            }
            AppEvent::FileChanged(file_event) => {
                // File watcher detected a change - parse and update
                let parsed = Parser::parse(&file_event.contents);
                self.state.borrow_mut().item_outputs.insert(file_event.item_id.clone(), parsed);
                self.state.borrow_mut().item_errors.remove(&file_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::StreamData(stream_event) => {
                // Stream received a line - parse and update
                // Note: Each line is treated as a complete output update
                let parsed = Parser::parse(&stream_event.data);
                self.state.borrow_mut().item_outputs.insert(stream_event.item_id.clone(), parsed);
                self.state.borrow_mut().item_errors.remove(&stream_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::DbusSignal(dbus_event) => {
                // D-Bus signal received - parse and update
                let parsed = Parser::parse(&dbus_event.data);
                self.state.borrow_mut().item_outputs.insert(dbus_event.item_id.clone(), parsed);
                self.state.borrow_mut().item_errors.remove(&dbus_event.item_id);
                self.widget.render_all(&self.state.borrow());
            }
            AppEvent::PostSignal { item_id, color } => {
                self.handle_post_signal(&item_id, color);
            }
            AppEvent::PostBlinkTimeout { item_id } => {
                self.handle_post_timeout(&item_id);
            }
            AppEvent::OrientationChanged(orientation) => {
                self.state.borrow_mut().orientation = orientation;
                self.widget.set_orientation(orientation);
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
    fn run_item(&self, item_id: &str) {
        let item = self.state.borrow().config.items
            .iter()
            .find(|i| i.id == item_id)
            .cloned();

        let Some(item) = item else { return };
        let tx = self.tx.clone();
        let id = item_id.to_string();

        match item.source {
            DataSource::Command { command, .. } => {
                CommandRunner::spawn(&command, move |result| {
                    match result {
                        Ok(output) => {
                            tx.send(AppEvent::ItemOutput { item_id: id, output }).ok();
                        }
                        Err(e) => {
                            tx.send(AppEvent::ItemError { item_id: id, error: e.to_string() }).ok();
                        }
                    }
                });
            }
            DataSource::File { path, .. } => {
                // Read file contents
                match std::fs::read_to_string(&path) {
                    Ok(output) => {
                        tx.send(AppEvent::ItemOutput { item_id: id, output }).ok();
                    }
                    Err(e) => {
                        tx.send(AppEvent::ItemError { item_id: id, error: e.to_string() }).ok();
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
    fn start_timers(app: &Rc<RefCell<App>>) {
        let items: Vec<_> = app.borrow().state.borrow().config.items.clone();

        // Check if we need to create a file watcher
        let has_file_sources = items.iter().any(|item| matches!(item.source, DataSource::File { .. }));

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
                            if let Err(e) = watcher.watch(path_buf.clone(), item.id.clone(), *debounce_ms) {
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
                tx.send(AppEvent::Poll { item_id: item_id.clone() }).ok();

                // Set up recurring timer
                glib::timeout_add_local(
                    std::time::Duration::from_millis(*interval_ms as u64),
                    move || {
                        tx.send(AppEvent::Poll { item_id: item_id.clone() }).ok();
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
            matches!(item.source, DataSource::Socket { .. } | DataSource::Fifo { .. })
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
        let has_dbus_sources = items.iter().any(|item| {
            matches!(item.source, DataSource::Dbus { .. })
        });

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
                if let DataSource::Dbus { bus, path, interface, signal } = &item.source {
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

        // Set up Post monitor FIFOs and initialize states
        for item in &items {
            if let DataSource::Post { channel, label, icon, default_color, idle_color, blink_on_ms, blink_off_ms } = &item.source {
                let fifo_path = format!("/tmp/richmon-post-{}", channel);

                // Initialize PostState
                let post_state = PostState {
                    blink_state: PostBlinkState::Idle,
                    label: label.clone(),
                    icon: icon.clone(),
                    default_color: default_color.clone(),
                    idle_color: idle_color.clone(),
                    blink_on_ms: *blink_on_ms,
                    blink_off_ms: *blink_off_ms,
                    timer_id: None,
                };

                app.borrow().state.borrow_mut().post_states.insert(item.id.clone(), post_state);

                // Initialize output with idle state
                {
                    let text = format!(
                        "<span foreground=\"{}\">{}</span>",
                        idle_color,
                        label
                    );

                    let output = ParsedOutput {
                        text: Some(text),
                        icon: icon.clone(),
                        ..Default::default()
                    };
                    app.borrow().state.borrow_mut().item_outputs.insert(item.id.clone(), output);
                }

                // Create FIFO if it doesn't exist
                let fifo_path_buf = std::path::PathBuf::from(&fifo_path);
                if !fifo_path_buf.exists() {
                    if let Err(e) = nix::unistd::mkfifo(&fifo_path_buf, nix::sys::stat::Mode::from_bits_truncate(0o644)) {
                        // EEXIST is fine - FIFO already exists
                        if e != nix::errno::Errno::EEXIST {
                            tracing::error!("Failed to create FIFO {}: {}", fifo_path, e);
                            continue;
                        }
                    }
                }

                // Spawn reader thread for the FIFO
                let tx = app.borrow().tx.clone();
                let item_id = item.id.clone();
                let fifo_path_clone = fifo_path.clone();

                std::thread::spawn(move || {
                    use std::io::{BufRead, BufReader};

                    loop {
                        // Open FIFO (blocks until writer connects)
                        let file = match std::fs::File::open(&fifo_path_clone) {
                            Ok(f) => f,
                            Err(e) => {
                                tracing::error!("Failed to open FIFO {}: {}", fifo_path_clone, e);
                                std::thread::sleep(std::time::Duration::from_secs(1));
                                continue;
                            }
                        };

                        let reader = BufReader::new(file);
                        for line in reader.lines() {
                            match line {
                                Ok(data) => {
                                    let data = data.trim();
                                    // Parse color if provided, or None for default
                                    let color = if data.is_empty() || !data.starts_with('#') {
                                        None
                                    } else {
                                        Some(data.to_string())
                                    };

                                    if tx.send(AppEvent::PostSignal {
                                        item_id: item_id.clone(),
                                        color,
                                    }).is_err() {
                                        // Channel closed, exit thread
                                        return;
                                    }
                                }
                                Err(e) => {
                                    tracing::warn!("Error reading from FIFO {}: {}", fifo_path_clone, e);
                                    break;
                                }
                            }
                        }
                        // File closed (writer disconnected), loop to reopen
                    }
                });

                tracing::info!("Post monitor '{}' listening on {}", item.id, fifo_path);
            }
        }
    }

    /// Stop all timers (simplified - just clears the legacy timer)
    fn stop_timer(&self) {
        if let Some(id) = self.timer_id.borrow_mut().take() {
            id.remove();
        }
    }

    /// Show configuration dialog
    fn show_config_dialog(&mut self) {
        use crate::ui::{ConfigDialog, DialogResult};

        // Get the toplevel window for the dialog parent
        let toplevel = self.plugin.container
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());

        let parent_window = match toplevel {
            Some(window) => window,
            None => {
                eprintln!("richmon: could not find parent window for dialog");
                return;
            }
        };

        // Show the config dialog
        let result = ConfigDialog::run(&parent_window, &self.state.borrow().config);

        match result {
            DialogResult::Save(new_config) => {
                // Save the new configuration
                self.state.borrow_mut().config = new_config.clone();

                // Persist to disk
                if let Some(ref path) = self.state.borrow().config_path {
                    if let Err(e) = new_config.save(path) {
                        eprintln!("richmon: failed to save config: {}", e);
                    }
                }

                // Restart timers with new configuration
                self.stop_timer();
                // Clear old outputs
                self.state.borrow_mut().item_outputs.clear();
                self.state.borrow_mut().item_errors.clear();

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

    /// Save configuration
    fn save_config(&self) {
        let state = self.state.borrow();
        if let Some(ref path) = state.config_path {
            if let Err(e) = state.config.save(path) {
                eprintln!("richmon: failed to save config: {}", e);
            }
        }
    }

    /// Handle post signal - implements blink state machine
    ///
    /// State transitions:
    /// - IDLE --[signal]--> BLINK_ON
    /// - BLINK_ON --[signal]--> BLINK_OFF_BUFFER (double-tap juice)
    /// - BLINK_OFF_BUFFER stays in buffer, pending_color updated
    fn handle_post_signal(&mut self, item_id: &str, color: Option<String>) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            tracing::warn!("Post signal for unknown item: {}", item_id);
            return;
        };

        // Determine color to use
        let blink_color = color.unwrap_or_else(|| post_state.default_color.clone());

        // Cancel any existing timer
        if let Some(timer_id) = post_state.timer_id.take() {
            timer_id.remove();
        }

        match &post_state.blink_state {
            PostBlinkState::Idle => {
                // Transition to BLINK_ON
                post_state.blink_state = PostBlinkState::BlinkOn { color: blink_color };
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
            PostBlinkState::BlinkOn { .. } => {
                // Double-tap juice: transition to BLINK_OFF_BUFFER
                post_state.blink_state = PostBlinkState::BlinkOffBuffer { pending_color: blink_color };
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
                post_state.blink_state = PostBlinkState::BlinkOffBuffer { pending_color: blink_color };
                // Timer continues running
            }
        }

        // Update the rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Handle post blink timeout
    fn handle_post_timeout(&mut self, item_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get_mut(item_id) else {
            return;
        };

        post_state.timer_id = None;

        match &post_state.blink_state {
            PostBlinkState::BlinkOn { .. } => {
                // Timeout from BLINK_ON -> IDLE
                post_state.blink_state = PostBlinkState::Idle;
            }
            PostBlinkState::BlinkOffBuffer { pending_color } => {
                // Timeout from BLINK_OFF_BUFFER -> BLINK_ON with pending color
                let color = pending_color.clone();
                post_state.blink_state = PostBlinkState::BlinkOn { color };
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
            PostBlinkState::Idle => {
                // Shouldn't happen, but safe to ignore
            }
        }

        // Update the rendered output
        drop(state);
        self.update_post_output(item_id);
        self.widget.render_all(&self.state.borrow());
    }

    /// Update ParsedOutput for a post monitor based on its current blink state
    fn update_post_output(&self, item_id: &str) {
        let mut state = self.state.borrow_mut();
        let Some(post_state) = state.post_states.get(item_id) else {
            return;
        };

        let (color, is_active) = match &post_state.blink_state {
            PostBlinkState::Idle => (post_state.idle_color.clone(), false),
            PostBlinkState::BlinkOn { color } => (color.clone(), true),
            PostBlinkState::BlinkOffBuffer { .. } => (post_state.idle_color.clone(), false),
        };

        // Build pango markup with color
        let text = format!(
            "<span foreground=\"{}\">{}</span>",
            color,
            post_state.label
        );

        let output = ParsedOutput {
            text: Some(text),
            icon: post_state.icon.clone(),
            ..Default::default()
        };

        state.item_outputs.insert(item_id.to_string(), output);
    }

    /// Cleanup before exit
    fn cleanup(&mut self) {
        self.stop_timer();
        self.save_config();
    }
}
