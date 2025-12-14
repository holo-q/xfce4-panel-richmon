//! Richmon - XFCE4 Panel Plugin
//!
//! A rich genmon replacement with context menus, popovers, and live streaming.
//!
//! This crate is compiled as a cdylib and loaded by XFCE4 panel.
//! The entry point is the `constructor` function called by the C shim.

mod xfce;
mod app;
mod config;
mod output;
mod exec;
mod ui;

use xfce::{XfcePanelPluginPointer, XfcePanelPlugin};
use tracing_subscriber::{prelude::*, EnvFilter};

/// Initialize logging with tracing ecosystem
///
/// Sink: journald (view with: journalctl -t richmon)
/// Level: RUST_LOG env var (default: info), e.g. RUST_LOG=richmon=debug
fn init_logging() {
    let env_filter = EnvFilter::try_from_env("RUST_LOG")
        .unwrap_or_else(|_| EnvFilter::new("richmon=info"));

    // Use journald as the sink - integrates with system logging
    // Set syslog identifier so logs appear under "richmon" not "wrapper-2.0"
    let journald_layer = tracing_journald::layer()
        .expect("Failed to connect to journald")
        .with_syslog_identifier("richmon".to_string());

    let subscriber = tracing_subscriber::registry()
        .with(env_filter)
        .with(journald_layer);

    let _ = tracing::subscriber::set_global_default(subscriber);
}

/// Entry point called by XFCE panel via C shim
///
/// This function is exported with C linkage and called when the plugin loads.
/// It initializes GTK and starts the application.
#[no_mangle]
pub extern "C" fn constructor(pointer: XfcePanelPluginPointer) {
    // Set up logging first
    init_logging();
    tracing::info!("richmon plugin starting");

    // Initialize GTK
    if gtk::init().is_err() {
        tracing::error!("Failed to initialize GTK");
        return;
    }

    // Wrap the raw pointer
    let plugin = XfcePanelPlugin::from_raw(pointer);

    // Start the application
    app::App::start(plugin);
}
