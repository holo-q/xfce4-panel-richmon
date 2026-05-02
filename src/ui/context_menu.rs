//! Context menu builder
//!
//! Builds GTK menus from MenuDef structures parsed from command output.
//! Supports action items, separators, submenus, icons, and confirmation dialogs.

use gtk::prelude::*;

use crate::exec::CommandRunner;
use crate::output::{MenuDef, MenuItem};

/// Context menu builder
///
/// Converts parsed MenuDef into a GTK menu that can be shown on right-click.
/// Menu items are connected to spawn commands via CommandRunner::spawn_click.
pub struct ContextMenu;

impl ContextMenu {
    /// Build a GTK menu from a MenuDef
    ///
    /// # Arguments
    /// * `menu_def` - The parsed menu definition
    /// * `_parent_widget` - The widget to attach the menu to (unused, kept for API compatibility)
    ///
    /// # Returns
    /// A fully constructed gtk::Menu ready to be shown
    #[tracing::instrument(skip(_parent_widget))]
    pub fn build(menu_def: &MenuDef, _parent_widget: &gtk::Widget) -> gtk::Menu {
        let menu = gtk::Menu::new();

        // Build all menu items
        for item in &menu_def.items {
            Self::build_menu_item(&menu, item);
        }

        menu.show_all();
        menu
    }

    /// Build a single menu item and add it to the menu
    ///
    /// Handles all three MenuItem variants:
    /// - Action: clickable item that runs a command
    /// - Separator: visual divider
    /// - Submenu: nested menu with its own items
    #[tracing::instrument(skip(menu))]
    fn build_menu_item(menu: &gtk::Menu, item: &MenuItem) {
        match item {
            MenuItem::Action {
                label,
                cmd,
                icon,
                confirm,
            } => {
                // Create menu item with label
                // Note: GTK3 rust bindings don't expose ImageMenuItem,
                // so we use a Box with Image + Label for icons
                let menu_item = if let Some(icon_name) = icon.as_deref() {
                    let item = gtk::MenuItem::new();
                    let hbox = gtk::Box::new(gtk::Orientation::Horizontal, 6);

                    let image = gtk::Image::from_icon_name(Some(icon_name), gtk::IconSize::Menu);
                    let label_widget = gtk::Label::new(Some(label));
                    label_widget.set_halign(gtk::Align::Start);

                    hbox.pack_start(&image, false, false, 0);
                    hbox.pack_start(&label_widget, true, true, 0);
                    item.add(&hbox);
                    item
                } else {
                    // Plain menu item without icon
                    gtk::MenuItem::with_label(label)
                };

                // Connect the activate signal to run the command
                let cmd = cmd.clone();
                let confirm_msg = confirm.clone();

                menu_item.connect_activate(move |widget| {
                    // If confirmation is required, show dialog first
                    if let Some(ref msg) = confirm_msg.as_deref() {
                        if !Self::show_confirmation_dialog(widget.upcast_ref(), msg) {
                            return; // User cancelled
                        }
                    }

                    // Execute the command in background
                    CommandRunner::spawn_click(&cmd);
                });

                menu.append(&menu_item);
            }

            MenuItem::Separator => {
                let separator = gtk::SeparatorMenuItem::new();
                menu.append(&separator);
            }

            MenuItem::Submenu { label, items } => {
                let submenu_item = gtk::MenuItem::with_label(label);
                let submenu = gtk::Menu::new();

                // Recursively build submenu items
                for sub_item in items {
                    Self::build_menu_item(&submenu, sub_item);
                }

                submenu_item.set_submenu(Some(&submenu));
                menu.append(&submenu_item);
            }
        }
    }

    /// Show a confirmation dialog and return whether user confirmed
    ///
    /// # Arguments
    /// * `parent` - The parent widget for the dialog
    /// * `message` - The confirmation message to display
    ///
    /// # Returns
    /// true if user clicked OK/Yes, false if cancelled
    #[tracing::instrument(skip(parent))]
    fn show_confirmation_dialog(parent: &gtk::Widget, message: &str) -> bool {
        let window = parent
            .toplevel()
            .and_then(|w| w.downcast::<gtk::Window>().ok());

        let dialog = gtk::MessageDialog::new(
            window.as_ref(),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            gtk::MessageType::Question,
            gtk::ButtonsType::OkCancel,
            message,
        );

        dialog.set_title("Confirm Action");

        let response = dialog.run();
        dialog.close();

        response == gtk::ResponseType::Ok
    }

    /// Show the menu at the current pointer position
    ///
    /// # Arguments
    /// * `menu` - The menu to show
    /// * `event` - The button press event that triggered the menu
    #[tracing::instrument(skip(menu, event))]
    pub fn popup(menu: &gtk::Menu, event: &gdk::EventButton) {
        // popup_easy is deprecated but simpler; alternatively use popup_at_pointer
        // For now, use the simpler popup_at_pointer with None to show at cursor
        #[allow(deprecated)]
        menu.popup_easy(event.button(), event.time());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[tracing::instrument]
    fn test_build_simple_menu() {
        gtk::init().ok();

        let menu_def = MenuDef {
            items: vec![
                MenuItem::Action {
                    label: "Refresh".to_string(),
                    cmd: "echo refresh".to_string(),
                    icon: Some("view-refresh".to_string()),
                    confirm: None,
                },
                MenuItem::Separator,
                MenuItem::Action {
                    label: "Quit".to_string(),
                    cmd: "echo quit".to_string(),
                    icon: None,
                    confirm: Some("Really quit?".to_string()),
                },
            ],
        };

        let widget = gtk::Label::new(Some("test"));
        let menu = ContextMenu::build(&menu_def, widget.upcast_ref());

        // Menu should have 3 children (2 items + 1 separator)
        assert_eq!(menu.children().len(), 3);
    }

    #[test]
    #[tracing::instrument]
    fn test_build_submenu() {
        gtk::init().ok();

        let menu_def = MenuDef {
            items: vec![
                MenuItem::Action {
                    label: "Top Level".to_string(),
                    cmd: "echo top".to_string(),
                    icon: None,
                    confirm: None,
                },
                MenuItem::Submenu {
                    label: "More Options".to_string(),
                    items: vec![
                        MenuItem::Action {
                            label: "Option A".to_string(),
                            cmd: "echo a".to_string(),
                            icon: None,
                            confirm: None,
                        },
                        MenuItem::Action {
                            label: "Option B".to_string(),
                            cmd: "echo b".to_string(),
                            icon: None,
                            confirm: None,
                        },
                    ],
                },
            ],
        };

        let widget = gtk::Label::new(Some("test"));
        let menu = ContextMenu::build(&menu_def, widget.upcast_ref());

        // Menu should have 2 children (1 action + 1 submenu)
        assert_eq!(menu.children().len(), 2);
    }
}
