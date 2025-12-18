//! D-Bus signal subscription
//!
//! Subscribes to D-Bus signals and forwards them to the GTK main loop.
//! Uses zbus's blocking API in background threads.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread;

use zbus::blocking::Connection;
use zbus::blocking::MessageIterator;
use zbus::MatchRule;

/// Event emitted when a D-Bus signal arrives
#[derive(Debug, Clone)]
pub struct DbusEvent {
    /// Unique key for this subscription (interface:signal)
    pub key: String,
    /// The signal body as a string (serialized args)
    pub data: String,
    /// Item ID associated with this subscription
    pub item_id: String,
}

/// D-Bus subscription specification
#[derive(Clone, Debug)]
pub struct DbusSpec {
    /// Bus type: "session" or "system"
    pub bus: String,
    /// Object path to watch
    pub path: String,
    /// Interface name
    pub interface: String,
    /// Signal name
    pub signal: String,
    /// Config item ID
    pub item_id: String,
}

/// Manages D-Bus signal subscriptions
///
/// Each subscription runs in its own thread, listening for signals
/// and forwarding them via glib channel.
pub struct DbusManager {
    /// glib channel for sending events to GTK main loop
    tx: glib::Sender<DbusEvent>,
    /// Stop flags keyed by item_id
    stop_flags: Arc<Mutex<HashMap<String, Arc<AtomicBool>>>>,
}

impl DbusManager {
    /// Create a new D-Bus manager
    #[tracing::instrument(skip_all)]
    pub fn new(tx: glib::Sender<DbusEvent>) -> Self {
        Self {
            tx,
            stop_flags: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    /// Subscribe to a D-Bus signal
    ///
    /// # Arguments
    /// * `spec` - The subscription specification
    #[tracing::instrument(skip(self), fields(item_id = %spec.item_id, bus = %spec.bus, interface = %spec.interface, signal = %spec.signal))]
    pub fn subscribe(&self, spec: DbusSpec) -> anyhow::Result<()> {
        let stop_flag = Arc::new(AtomicBool::new(false));
        let item_id = spec.item_id.clone();

        // Store the stop flag
        {
            let mut flags = self.stop_flags.lock().unwrap();
            flags.insert(item_id.clone(), stop_flag.clone());
        }

        let tx = self.tx.clone();
        let stop_flags = self.stop_flags.clone();

        thread::spawn(move || {
            if let Err(e) = Self::signal_loop(&spec, &tx, &stop_flag) {
                eprintln!(
                    "richmon: D-Bus signal loop error for {}: {}",
                    spec.item_id, e
                );
            }

            // Clean up on exit
            let mut flags = stop_flags.lock().unwrap();
            flags.remove(&item_id);
        });

        Ok(())
    }

    /// Cancel a subscription by item ID
    #[tracing::instrument(skip(self))]
    pub fn unsubscribe(&self, item_id: &str) {
        let flags = self.stop_flags.lock().unwrap();
        if let Some(flag) = flags.get(item_id) {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Cancel all subscriptions
    #[tracing::instrument(skip_all)]
    pub fn unsubscribe_all(&self) {
        let flags = self.stop_flags.lock().unwrap();
        for flag in flags.values() {
            flag.store(true, Ordering::SeqCst);
        }
    }

    /// Signal loop - connects and listens until stopped
    #[tracing::instrument(skip_all, fields(item_id = %spec.item_id, bus = %spec.bus, interface = %spec.interface, signal = %spec.signal))]
    fn signal_loop(
        spec: &DbusSpec,
        tx: &glib::Sender<DbusEvent>,
        stop_flag: &AtomicBool,
    ) -> anyhow::Result<()> {
        // Connect to the appropriate bus
        let connection = if spec.bus == "system" {
            Connection::system()?
        } else {
            Connection::session()?
        };

        // Build match rule for the signal
        // Match rule format: type='signal',interface='...',member='...',path='...'
        let rule = MatchRule::builder()
            .msg_type(zbus::message::Type::Signal)
            .interface(spec.interface.as_str())?
            .member(spec.signal.as_str())?
            .path(spec.path.as_str())?
            .build();

        // Add the match rule to receive signals
        let proxy = zbus::blocking::fdo::DBusProxy::new(&connection)?;
        proxy.add_match_rule(rule.clone())?;

        // Create message iterator
        let mut iter = MessageIterator::from(&connection);

        let key = format!("{}:{}", spec.interface, spec.signal);

        // Loop waiting for signals
        loop {
            if stop_flag.load(Ordering::SeqCst) {
                break;
            }

            // Wait for next message with timeout
            // The blocking iterator doesn't have a direct timeout, so we use
            // try_for_each with a short iteration
            match iter.next() {
                Some(result) => {
                    match result {
                        Ok(msg) => {
                            // Check if this is our signal
                            if let Some(member) = msg.member() {
                                if member.as_str() == spec.signal {
                                    // Extract the signal body as string
                                    let data = Self::message_to_string(&msg);

                                    let event = DbusEvent {
                                        key: key.clone(),
                                        data,
                                        item_id: spec.item_id.clone(),
                                    };

                                    if tx.send(event).is_err() {
                                        break; // Channel closed
                                    }
                                }
                            }
                        }
                        Err(e) => {
                            eprintln!("richmon: D-Bus message error: {}", e);
                        }
                    }
                }
                None => {
                    // Iterator exhausted (shouldn't happen for D-Bus)
                    break;
                }
            }
        }

        // Remove match rule on exit
        let _ = proxy.remove_match_rule(rule);

        Ok(())
    }

    /// Convert a D-Bus message body to a string representation
    #[tracing::instrument(skip_all)]
    fn message_to_string(msg: &zbus::Message) -> String {
        // Try to get the body as a dynamic Value and serialize it
        match msg.body().deserialize::<zbus::zvariant::OwnedValue>() {
            Ok(value) => format!("{:?}", value),
            Err(_) => {
                // Fallback: just indicate signal received
                String::from("<signal>")
            }
        }
    }
}

impl Drop for DbusManager {
    #[tracing::instrument(skip_all)]
    fn drop(&mut self) {
        self.unsubscribe_all();
    }
}
