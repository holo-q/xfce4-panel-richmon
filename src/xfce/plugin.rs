//! Safe wrapper around XfcePanelPlugin
//!
//! Provides a Rust-friendly interface to the XFCE panel plugin widget.

use glib::translate::*;
use gtk::prelude::*;
use std::ffi::CStr;

use super::ffi::{self, XfcePanelPluginMode, XfcePanelPluginPointer, XfceScreenPosition};

/// Safe wrapper around XfcePanelPlugin
pub struct XfcePanelPlugin {
    pointer: XfcePanelPluginPointer,
    pub container: gtk::Container,
}

impl XfcePanelPlugin {
    /// Create from raw pointer (called from constructor)
    #[tracing::instrument]
    pub fn from_raw(pointer: XfcePanelPluginPointer) -> Self {
        let container: gtk::Container =
            unsafe { gtk::Widget::from_glib_none(pointer).downcast().unwrap() };

        XfcePanelPlugin { pointer, container }
    }

    /// Get plugin unique ID (e.g., "richmon-1")
    #[tracing::instrument(skip(self))]
    pub fn id(&self) -> String {
        unsafe {
            let ptr = ffi::xfce_panel_plugin_get_id(self.pointer);
            if ptr.is_null() {
                return String::from("unknown");
            }
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }

    /// Get plugin name (e.g., "richmon")
    #[tracing::instrument(skip(self))]
    pub fn name(&self) -> String {
        unsafe {
            let ptr = ffi::xfce_panel_plugin_get_name(self.pointer);
            if ptr.is_null() {
                return String::from("richmon");
            }
            CStr::from_ptr(ptr).to_string_lossy().into_owned()
        }
    }

    /// Get panel orientation
    #[tracing::instrument(skip(self))]
    pub fn orientation(&self) -> gtk::Orientation {
        unsafe {
            let raw = ffi::xfce_panel_plugin_get_orientation(self.pointer);
            if raw == gtk_sys::GTK_ORIENTATION_VERTICAL {
                gtk::Orientation::Vertical
            } else {
                gtk::Orientation::Horizontal
            }
        }
    }

    /// Get panel size in pixels
    #[tracing::instrument(skip(self))]
    pub fn size(&self) -> i32 {
        unsafe { ffi::xfce_panel_plugin_get_size(self.pointer) }
    }

    /// Get icon size for this panel
    #[tracing::instrument(skip(self))]
    pub fn icon_size(&self) -> i32 {
        unsafe { ffi::xfce_panel_plugin_get_icon_size(self.pointer) }
    }

    /// Get screen position
    #[tracing::instrument(skip(self))]
    pub fn screen_position(&self) -> XfceScreenPosition {
        unsafe { ffi::xfce_panel_plugin_get_screen_position(self.pointer) }
    }

    /// Get plugin mode
    #[tracing::instrument(skip(self))]
    pub fn mode(&self) -> XfcePanelPluginMode {
        unsafe { ffi::xfce_panel_plugin_get_mode(self.pointer) }
    }

    /// Register a widget for action menu (right-click)
    #[tracing::instrument(skip(self, widget))]
    pub fn add_action_widget(&self, widget: &impl IsA<gtk::Widget>) {
        unsafe {
            ffi::xfce_panel_plugin_add_action_widget(
                self.pointer,
                widget.as_ref().to_glib_none().0,
            );
        }
    }

    /// Show the configure dialog entry in menu
    #[tracing::instrument(skip(self))]
    pub fn menu_show_configure(&self) {
        unsafe {
            ffi::xfce_panel_plugin_menu_show_configure(self.pointer);
        }
    }

    /// Show the about dialog entry in menu
    #[tracing::instrument(skip(self))]
    pub fn menu_show_about(&self) {
        unsafe {
            ffi::xfce_panel_plugin_menu_show_about(self.pointer);
        }
    }

    /// Get config file save location
    #[tracing::instrument(skip(self))]
    pub fn config_path(&self) -> Option<std::path::PathBuf> {
        unsafe {
            let ptr = ffi::xfce_panel_plugin_save_location(self.pointer, 1);
            if ptr.is_null() {
                return None;
            }
            let path = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            glib_sys::g_free(ptr as *mut _);
            // Convert .rc path to .json
            let path = path.replace(".rc", ".json");
            Some(std::path::PathBuf::from(path))
        }
    }

    /// Connect to orientation-changed signal
    #[tracing::instrument(skip(self, f))]
    pub fn connect_orientation_changed<F: Fn(gtk::Orientation) + 'static>(&self, f: F) {
        self.container
            .connect_local("orientation-changed", false, move |values| {
                let orientation = values[1]
                    .get::<gtk::Orientation>()
                    .unwrap_or(gtk::Orientation::Horizontal);
                f(orientation);
                None
            });
    }

    /// Connect to size-changed signal
    #[tracing::instrument(skip(self, f))]
    pub fn connect_size_changed<F: Fn(i32) -> bool + 'static>(&self, f: F) {
        self.container
            .connect_local("size-changed", false, move |values| {
                let size = values[1].get::<i32>().unwrap_or(24);
                Some(f(size).to_value())
            });
    }

    /// Connect to free-data signal (cleanup)
    #[tracing::instrument(skip(self, f))]
    pub fn connect_free_data<F: Fn() + 'static>(&self, f: F) {
        self.container.connect_local("free-data", false, move |_| {
            f();
            None
        });
    }

    /// Connect to save signal
    #[tracing::instrument(skip(self, f))]
    pub fn connect_save<F: Fn() + 'static>(&self, f: F) {
        self.container.connect_local("save", false, move |_| {
            f();
            None
        });
    }

    /// Connect to configure-plugin signal
    #[tracing::instrument(skip(self, f))]
    pub fn connect_configure_plugin<F: Fn() + 'static>(&self, f: F) {
        self.container
            .connect_local("configure-plugin", false, move |_| {
                f();
                None
            });
    }

    /// Connect to about signal
    #[tracing::instrument(skip(self, f))]
    pub fn connect_about<F: Fn() + 'static>(&self, f: F) {
        self.container.connect_local("about", false, move |_| {
            f();
            None
        });
    }

    /// Connect to remote-event signal (for xfce4-panel --plugin-event refresh)
    #[tracing::instrument(skip(self, f))]
    pub fn connect_remote_event<F: Fn(&str, &glib::Value) -> bool + 'static>(&self, f: F) {
        self.container
            .connect_local("remote-event", false, move |values| {
                let name = values[1].get::<&str>().unwrap_or("");
                let value = &values[2];
                Some(f(name, value).to_value())
            });
    }
}
