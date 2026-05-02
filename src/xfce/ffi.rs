//! Raw FFI bindings to libxfce4panel and libxfce4util
//!
//! These are minimal bindings - just enough to register as a panel plugin
//! and respond to panel events. Configuration uses serde JSON instead of xfconf.

use glib_sys::gboolean;
use libc::{c_char, c_int};

/// Opaque pointer to XfcePanelPlugin widget
pub type XfcePanelPluginPointer = *mut gtk_sys::GtkWidget;

/// Panel screen position - where the panel is located on screen
#[allow(dead_code)]
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XfceScreenPosition {
    None,
    NorthWestHorizontal,
    North,
    NorthEastHorizontal,
    NorthWestVertical,
    West,
    SouthWestVertical,
    NorthEastVertical,
    East,
    SouthEastVertical,
    SouthWestHorizontal,
    South,
    SouthEastHorizontal,
    FloatingHorizontal,
    FloatingVertical,
}

/// Panel plugin mode - orientation and layout style
#[allow(dead_code)]
#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum XfcePanelPluginMode {
    Horizontal,
    Vertical,
    Deskbar,
}

#[link(name = "xfce4panel-2.0")]
extern "C" {
    // Plugin identity
    pub fn xfce_panel_plugin_get_name(plugin: XfcePanelPluginPointer) -> *const c_char;
    pub fn xfce_panel_plugin_get_id(plugin: XfcePanelPluginPointer) -> *const c_char;
    pub fn xfce_panel_plugin_get_display_name(plugin: XfcePanelPluginPointer) -> *const c_char;

    // Panel geometry
    pub fn xfce_panel_plugin_get_orientation(
        plugin: XfcePanelPluginPointer,
    ) -> gtk_sys::GtkOrientation;
    pub fn xfce_panel_plugin_get_screen_position(
        plugin: XfcePanelPluginPointer,
    ) -> XfceScreenPosition;
    pub fn xfce_panel_plugin_get_size(plugin: XfcePanelPluginPointer) -> c_int;
    pub fn xfce_panel_plugin_get_mode(plugin: XfcePanelPluginPointer) -> XfcePanelPluginMode;
    pub fn xfce_panel_plugin_get_nrows(plugin: XfcePanelPluginPointer) -> c_int;
    pub fn xfce_panel_plugin_get_icon_size(plugin: XfcePanelPluginPointer) -> c_int;

    // Plugin expansion
    pub fn xfce_panel_plugin_get_expand(plugin: XfcePanelPluginPointer) -> gboolean;
    pub fn xfce_panel_plugin_set_expand(plugin: XfcePanelPluginPointer, expand: gboolean);

    // Menu integration
    pub fn xfce_panel_plugin_menu_show_about(plugin: XfcePanelPluginPointer);
    pub fn xfce_panel_plugin_menu_show_configure(plugin: XfcePanelPluginPointer);
    pub fn xfce_panel_plugin_add_action_widget(
        plugin: XfcePanelPluginPointer,
        widget: *mut gtk_sys::GtkWidget,
    );
    pub fn xfce_panel_plugin_menu_insert_item(
        plugin: XfcePanelPluginPointer,
        item: *mut gtk_sys::GtkMenuItem,
    );

    // Configuration file paths (we use these for JSON config location)
    pub fn xfce_panel_plugin_lookup_rc_file(plugin: XfcePanelPluginPointer) -> *mut c_char;
    pub fn xfce_panel_plugin_save_location(
        plugin: XfcePanelPluginPointer,
        create: gboolean,
    ) -> *mut c_char;
}

#[link(name = "xfce4util")]
extern "C" {
    // Resource path helpers
    pub fn xfce_resource_save_location(
        resource_type: c_int,
        rel_path: *const c_char,
        create: gboolean,
    ) -> *mut c_char;
}
