//! File watching with inotify debouncing
//!
//! Watches files for changes and sends updates through glib's channel system.
//! Handles files that don't exist yet by watching the parent directory.
//! Debounces rapid changes to avoid thrashing.
//!
//! Design:
//! - Uses notify crate's inotify backend on Linux
//! - Processes events in a background thread
//! - Sends updates to GTK main loop via glib::Sender
//! - Debouncing prevents excessive file reads during rapid changes
//!
//! Tracing:
//! - All events logged at debug level for diagnostics
//! - View with: RUST_LOG=richmon=debug journalctl -t richmon -f

use notify::{
    Config, Event, EventKind, RecommendedWatcher, RecursiveMode, Watcher,
};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{debug, error, info, warn};

/// Event sent when a watched file changes
#[derive(Debug, Clone)]
pub struct FileChangeEvent {
    /// Path to the file that changed
    pub path: PathBuf,
    /// Contents of the file
    pub contents: String,
    /// Item ID associated with this file (for routing to correct item)
    pub item_id: String,
}

/// Manages file watching for multiple files
///
/// Each file can have a different debounce interval. The watcher handles:
/// - Files that don't exist yet (watches parent dir)
/// - Debouncing rapid changes
/// - Reading file contents on change
/// - Sending updates to GTK main loop
pub struct FileWatcherManager {
    /// The underlying inotify watcher (kept alive for the duration)
    _watcher: Arc<Mutex<RecommendedWatcher>>,
    /// Paths being watched: file_path -> (item_id, debounce_ms)
    watched_paths: Arc<Mutex<HashMap<PathBuf, (String, u32)>>>,
}

impl FileWatcherManager {
    /// Create a new file watcher manager
    ///
    /// # Arguments
    /// * `tx` - glib channel to send FileChangeEvents to GTK main loop
    #[tracing::instrument(skip_all)]
    pub fn new(tx: glib::Sender<FileChangeEvent>) -> anyhow::Result<Self> {
        let (event_tx, event_rx) = channel();
        let watched_paths = Arc::new(Mutex::new(HashMap::new()));
        let last_events = Arc::new(Mutex::new(HashMap::<PathBuf, Instant>::new()));

        // Create the inotify watcher
        let config = Config::default();
        let watcher = RecommendedWatcher::new(
            move |res| {
                let _ = event_tx.send(res);
            },
            config,
        )?;

        let watcher = Arc::new(Mutex::new(watcher));

        // Spawn background thread to process notify events
        let watched_paths_clone = watched_paths.clone();
        let last_events_clone = last_events.clone();

        std::thread::spawn(move || {
            Self::event_loop(event_rx, watched_paths_clone, last_events_clone, tx);
        });

        Ok(Self {
            _watcher: watcher,
            watched_paths,
        })
    }

    /// Watch a file for changes
    ///
    /// # Arguments
    /// * `path` - Path to the file to watch
    /// * `item_id` - Item ID to associate with this file (for event routing)
    /// * `debounce_ms` - Minimum time between change notifications (milliseconds)
    ///
    /// If the file doesn't exist, watches the parent directory and waits for creation.
    #[tracing::instrument(skip(self))]
    pub fn watch(&self, path: PathBuf, item_id: String, debounce_ms: u32) -> anyhow::Result<()> {
        let watch_path = if path.exists() {
            path.clone()
        } else {
            // File doesn't exist yet - watch parent directory for creation
            path.parent()
                .ok_or_else(|| anyhow::anyhow!("Path has no parent: {}", path.display()))?
                .to_path_buf()
        };

        // Start watching with inotify (non-recursive for efficiency)
        self._watcher
            .lock()
            .unwrap()
            .watch(&watch_path, RecursiveMode::NonRecursive)?;

        // Register this path with its metadata
        self.watched_paths
            .lock()
            .unwrap()
            .insert(path.clone(), (item_id.clone(), debounce_ms));

        // Log that we're watching this file
        if path.exists() {
            info!(
                path = %path.display(),
                item_id = %item_id,
                debounce_ms = debounce_ms,
                "File watcher registered for existing file"
            );
        } else {
            info!(
                path = %path.display(),
                watch_path = %watch_path.display(),
                item_id = %item_id,
                debounce_ms = debounce_ms,
                "File watcher registered for creation (watching parent)"
            );
        }

        Ok(())
    }

    /// Stop watching a file
    #[tracing::instrument(skip(self))]
    pub fn unwatch(&self, path: &Path) -> anyhow::Result<()> {
        let watch_path = if path.exists() {
            path
        } else {
            path.parent()
                .ok_or_else(|| anyhow::anyhow!("Path has no parent"))?
        };

        // Remove from watcher
        self._watcher.lock().unwrap().unwatch(watch_path)?;

        // Remove from tracked paths
        self.watched_paths.lock().unwrap().remove(path);

        Ok(())
    }

    /// Event processing loop (runs in background thread)
    ///
    /// Receives inotify events, debounces them, reads file contents,
    /// and sends FileChangeEvents to the GTK main loop.
    #[tracing::instrument(skip_all)]
    fn event_loop(
        event_rx: std::sync::mpsc::Receiver<notify::Result<Event>>,
        watched_paths: Arc<Mutex<HashMap<PathBuf, (String, u32)>>>,
        last_events: Arc<Mutex<HashMap<PathBuf, Instant>>>,
        tx: glib::Sender<FileChangeEvent>,
    ) {
        debug!("File watcher event loop started");

        while let Ok(result) = event_rx.recv() {
            match result {
                Ok(event) => {
                    debug!(
                        kind = ?event.kind,
                        paths = ?event.paths,
                        "inotify event received"
                    );

                    // Only care about modify/create events (ignore delete, access, etc.)
                    if !matches!(
                        event.kind,
                        EventKind::Modify(_) | EventKind::Create(_)
                    ) {
                        debug!(kind = ?event.kind, "Ignoring non-modify/create event");
                        continue;
                    }

                    // Process each path in the event
                    for path in event.paths {
                        // Check if this is a path we're watching
                        let watched = watched_paths.lock().unwrap();
                        let watched_keys: Vec<_> = watched.keys().cloned().collect();
                        let (item_id, debounce_ms) = match watched.get(&path) {
                            Some(data) => data.clone(),
                            None => {
                                debug!(
                                    event_path = %path.display(),
                                    watched_paths = ?watched_keys,
                                    "Event path not in watched set - skipping"
                                );
                                continue;
                            }
                        };
                        drop(watched);

                        debug!(
                            path = %path.display(),
                            item_id = %item_id,
                            "Matched watched path"
                        );

                        // Debounce: check if enough time has passed since last event
                        let now = Instant::now();
                        let mut last_events_guard = last_events.lock().unwrap();

                        let should_process = if let Some(&last_time) = last_events_guard.get(&path)
                        {
                            let elapsed = now.duration_since(last_time);
                            let threshold = Duration::from_millis(debounce_ms as u64);
                            if elapsed >= threshold {
                                true
                            } else {
                                debug!(
                                    path = %path.display(),
                                    elapsed_ms = elapsed.as_millis(),
                                    debounce_ms = debounce_ms,
                                    "Debouncing - too soon since last event"
                                );
                                false
                            }
                        } else {
                            true // First event for this file
                        };

                        if !should_process {
                            continue;
                        }

                        // Update last event time
                        last_events_guard.insert(path.clone(), now);
                        drop(last_events_guard);

                        // Read file contents
                        match std::fs::read_to_string(&path) {
                            Ok(contents) => {
                                info!(
                                    path = %path.display(),
                                    item_id = %item_id,
                                    bytes = contents.len(),
                                    "File changed - sending update"
                                );

                                // Send to GTK main loop via glib channel
                                let change_event = FileChangeEvent {
                                    path: path.clone(),
                                    contents,
                                    item_id,
                                };

                                if let Err(e) = tx.send(change_event) {
                                    error!(
                                        error = %e,
                                        "Failed to send file change event to GTK"
                                    );
                                }
                            }
                            Err(e) => {
                                warn!(
                                    path = %path.display(),
                                    error = %e,
                                    "Failed to read changed file"
                                );
                            }
                        }
                    }
                }
                Err(e) => {
                    error!(error = %e, "File watch error from inotify");
                }
            }
        }

        warn!("File watcher event loop ended - channel closed");
    }
}

