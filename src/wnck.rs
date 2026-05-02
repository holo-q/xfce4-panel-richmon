//! Workspace tracking via WNCK.
//!
//! Richmon needs the active workspace to render monitor-provider semantics like
//! `highlight_bg`. Providers still report domain facts, such as which workspace
//! a dot belongs to; richmon owns the window-manager truth and the visual style.

pub use wnck_rs::{set_client_type, ClientType, Screen};

pub fn init() {
    tracing::info!("wnck::init BEGIN - setting client type to Pager");
    set_client_type(ClientType::Pager);
    tracing::info!("wnck::init END");
}

pub fn active_workspace_number() -> Option<i32> {
    let result = Screen::get_default()?
        .active_workspace()
        .map(|ws| ws.get_number());
    tracing::debug!(workspace = ?result, "active_workspace_number");
    result
}

pub fn connect_active_workspace_changed<F: Fn() + 'static>(f: F) {
    tracing::debug!("connect_active_workspace_changed - registering signal handler");
    if let Some(screen) = Screen::get_default() {
        screen.connect_active_workspace_changed(move |_| {
            tracing::debug!("SIGNAL: active_workspace_changed fired");
            f();
        });
    } else {
        tracing::error!("connect_active_workspace_changed - no default screen available");
    }
}
