//! Configuration dialog UI
//!
//! Dialog for selecting which monitors from monitors.toml to display.
//! The dialog reads available monitors from the Spaceship ground truth
//! and lets the user pick which ones this panel instance should show.

use gtk::prelude::*;
use std::rc::Rc;
use std::cell::RefCell;

use crate::config::{InstanceConfig, MonitorsToml};

/// Configuration dialog result
pub enum DialogResult {
    /// User clicked OK with modified instance config
    Save(InstanceConfig),
    /// User cancelled
    Cancel,
}

/// Main configuration dialog
pub struct ConfigDialog;

impl ConfigDialog {
    /// Create and show the configuration dialog
    ///
    /// Shows available monitors from monitors.toml and lets user select which
    /// ones to display. Returns the updated InstanceConfig with selected monitor IDs.
    #[tracing::instrument(skip(parent))]
    pub fn run(
        parent: &gtk::Window,
        monitors_toml: &MonitorsToml,
        instance_config: &InstanceConfig,
    ) -> DialogResult {
        let dialog = gtk::Dialog::with_buttons(
            Some("Richmon Configuration"),
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("OK", gtk::ResponseType::Ok),
            ],
        );

        dialog.set_default_size(450, 400);

        // Track selected monitor IDs
        let selected_ids: Rc<RefCell<Vec<String>>> =
            Rc::new(RefCell::new(instance_config.monitor_ids.clone()));

        // Track lane selection (preserves existing lane, allows changing)
        let selected_lane: Rc<RefCell<Option<String>>> =
            Rc::new(RefCell::new(instance_config.lane.clone()));

        // Track label settings
        let use_label = Rc::new(RefCell::new(instance_config.use_label));
        let label_text = Rc::new(RefCell::new(instance_config.label.clone()));

        // Main content
        let content_area = dialog.content_area();
        content_area.set_spacing(12);
        content_area.set_margin(12);

        // Available monitors section
        let monitors_frame = gtk::Frame::new(Some("Available Monitors"));
        let monitors_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        monitors_box.set_margin(8);

        // Info label
        let info_label = gtk::Label::new(Some(
            "Select monitors to display from ~/Workspace/monitors.toml"
        ));
        info_label.set_halign(gtk::Align::Start);
        info_label.set_margin_bottom(8);
        monitors_box.pack_start(&info_label, false, false, 0);

        // Get all available monitor IDs
        let available_ids = monitors_toml.available_ids();

        if available_ids.is_empty() {
            let empty_label = gtk::Label::new(Some(
                "No monitors defined in monitors.toml.\nAdd [post.*], [command.*], or [file.*] sections."
            ));
            empty_label.set_halign(gtk::Align::Start);
            monitors_box.pack_start(&empty_label, false, false, 0);
        } else {
            // Scrolled window for monitor checkboxes
            let scrolled = gtk::ScrolledWindow::new(
                None::<&gtk::Adjustment>,
                None::<&gtk::Adjustment>,
            );
            scrolled.set_policy(gtk::PolicyType::Never, gtk::PolicyType::Automatic);
            scrolled.set_vexpand(true);

            let checkbox_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
            checkbox_box.set_margin(4);

            // Create checkbox for each available monitor
            for monitor_id in &available_ids {
                let is_selected = instance_config.monitor_ids.contains(monitor_id);

                let checkbox = gtk::CheckButton::with_label(monitor_id);
                checkbox.set_active(is_selected);

                // Add description based on monitor type
                let description = Self::get_monitor_description(monitors_toml, monitor_id);
                if !description.is_empty() {
                    checkbox.set_tooltip_text(Some(&description));
                }

                // Track selection changes
                let selected_ids = selected_ids.clone();
                let monitor_id = monitor_id.clone();
                checkbox.connect_toggled(move |check| {
                    let mut ids = selected_ids.borrow_mut();
                    if check.is_active() {
                        if !ids.contains(&monitor_id) {
                            ids.push(monitor_id.clone());
                        }
                    } else {
                        ids.retain(|id| id != &monitor_id);
                    }
                });

                checkbox_box.pack_start(&checkbox, false, false, 0);
            }

            scrolled.add(&checkbox_box);
            monitors_box.pack_start(&scrolled, true, true, 0);
        }

        monitors_frame.add(&monitors_box);
        content_area.pack_start(&monitors_frame, true, true, 0);

        // Label settings section
        let label_frame = gtk::Frame::new(Some("Label Settings"));
        let label_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        label_box.set_margin(8);

        // Use label checkbox
        let use_label_check = gtk::CheckButton::with_label("Show Label");
        use_label_check.set_active(instance_config.use_label);
        {
            let use_label = use_label.clone();
            use_label_check.connect_toggled(move |check| {
                *use_label.borrow_mut() = check.is_active();
            });
        }

        // Label text entry
        let label_entry_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label_label = gtk::Label::new(Some("Label Text:"));
        label_label.set_halign(gtk::Align::Start);
        let label_entry = gtk::Entry::new();
        label_entry.set_text(&instance_config.label);
        label_entry.set_hexpand(true);
        {
            let label_text = label_text.clone();
            label_entry.connect_changed(move |entry| {
                *label_text.borrow_mut() = entry.text().to_string();
            });
        }
        label_entry_box.pack_start(&label_label, false, false, 0);
        label_entry_box.pack_start(&label_entry, true, true, 0);

        label_box.pack_start(&use_label_check, false, false, 0);
        label_box.pack_start(&label_entry_box, false, false, 0);

        label_frame.add(&label_box);
        content_area.pack_start(&label_frame, false, false, 0);

        // Lane selection section
        let lane_frame = gtk::Frame::new(Some("Lane Selection"));
        let lane_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        lane_box.set_margin(8);

        let lane_info = gtk::Label::new(Some(
            "Lanes define monitor groups with layout. Select a lane to enable grouped display."
        ));
        lane_info.set_halign(gtk::Align::Start);
        lane_info.set_line_wrap(true);
        lane_box.pack_start(&lane_info, false, false, 0);

        let lane_combo_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let lane_label = gtk::Label::new(Some("Lane:"));
        lane_label.set_halign(gtk::Align::Start);

        let lane_combo = gtk::ComboBoxText::new();
        lane_combo.append(Some(""), "(None - use monitor list)");

        // Add available lanes from monitors.toml
        let lane_names: Vec<String> = monitors_toml.lane.keys().cloned().collect();
        for lane_name in &lane_names {
            lane_combo.append(Some(lane_name), lane_name);
        }

        // Set active lane
        if let Some(ref current_lane) = instance_config.lane {
            lane_combo.set_active_id(Some(current_lane));
        } else {
            lane_combo.set_active_id(Some(""));
        }

        // Track lane changes
        {
            let selected_lane = selected_lane.clone();
            lane_combo.connect_changed(move |combo| {
                let active_id = combo.active_id();
                *selected_lane.borrow_mut() = active_id
                    .filter(|id| !id.is_empty())
                    .map(|id| id.to_string());
            });
        }

        lane_combo_box.pack_start(&lane_label, false, false, 0);
        lane_combo_box.pack_start(&lane_combo, true, true, 0);
        lane_box.pack_start(&lane_combo_box, false, false, 0);

        lane_frame.add(&lane_box);
        content_area.pack_start(&lane_frame, false, false, 0);

        // Help text
        let help_label = gtk::Label::new(Some(
            "Monitor definitions are in ~/Workspace/monitors.toml.\n\
             Edit that file and save to live-reload changes."
        ));
        help_label.set_halign(gtk::Align::Start);
        help_label.set_margin_top(8);
        content_area.pack_start(&help_label, false, false, 0);

        dialog.show_all();

        // Run dialog and collect result
        let response = dialog.run();
        let result = if response == gtk::ResponseType::Ok {
            DialogResult::Save(InstanceConfig {
                lane: selected_lane.borrow().clone(),
                monitor_ids: selected_ids.borrow().clone(),
                use_label: *use_label.borrow(),
                label: label_text.borrow().clone(),
            })
        } else {
            DialogResult::Cancel
        };

        dialog.close();
        result
    }

    /// Get human-readable description for a monitor
    #[tracing::instrument]
    fn get_monitor_description(toml: &MonitorsToml, monitor_id: &str) -> String {
        if let Some(channel) = monitor_id.strip_prefix("post.") {
            if let Some(def) = toml.post.get(channel) {
                return format!(
                    "Post monitor: {}\nBlinks on signal to channel '{}'",
                    def.label, channel
                );
            }
        }

        if let Some(id) = monitor_id.strip_prefix("command.") {
            if let Some(def) = toml.command.get(id) {
                return format!(
                    "Command: {}\nInterval: {}ms",
                    def.command, def.interval_ms
                );
            }
        }

        if let Some(id) = monitor_id.strip_prefix("file.") {
            if let Some(def) = toml.file.get(id) {
                return format!("File: {}", def.path);
            }
        }

        String::new()
    }
}
