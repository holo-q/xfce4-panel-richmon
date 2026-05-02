//! Richmon - XFCE4 Panel Plugin
//!
//! A rich genmon replacement with context menus, popovers, and live streaming.
//!
//! This crate is compiled as a cdylib and loaded by XFCE4 panel.
//! The entry point is the `constructor` function called by the C shim.

mod app;
mod config;
mod exec;
mod output;
mod ui;
mod wnck;
mod xfce;

use xfce::{XfcePanelPlugin, XfcePanelPluginPointer};

/// Entry point called by XFCE panel via C shim
///
/// This function is exported with C linkage and called when the plugin loads.
/// It initializes GTK and starts the application.
#[no_mangle]
pub extern "C" fn constructor(pointer: XfcePanelPluginPointer) {
    // Set up logging first - uses shared spaceship-std for centralized config
    // Sink: journald (view with: journalctl -t richmon)
    // Level: ~/Workspace/logging.toml, hot-reloaded on SIGHUP
    spaceship_std::init_logging!("richmon", &spaceship_std::LoggingArgs::default());
    tracing::info!("richmon plugin starting");

    // Initialize GTK
    if gtk::init().is_err() {
        tracing::error!("Failed to initialize GTK");
        return;
    }

    wnck::init();

    // Wrap the raw pointer
    let plugin = XfcePanelPlugin::from_raw(pointer);

    // Start the application
    app::App::start(plugin);
}
