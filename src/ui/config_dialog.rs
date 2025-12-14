//! Configuration dialog UI
//!
//! Modal dialog for editing plugin configuration. Supports adding/removing
//! monitor items, configuring data sources, and label settings.

use gtk::prelude::*;
use std::rc::Rc;
use std::cell::RefCell;

use crate::config::{Config, MonitorItem, DataSource};

/// Configuration dialog result
pub enum DialogResult {
    /// User clicked OK with modified config
    Save(Config),
    /// User cancelled
    Cancel,
}

/// Main configuration dialog
pub struct ConfigDialog {
    dialog: gtk::Dialog,
    config: Rc<RefCell<Config>>,
    notebook: gtk::Notebook,
    item_pages: Rc<RefCell<Vec<ItemPage>>>,
}

/// A single item configuration page
struct ItemPage {
    /// Page index in notebook
    page_index: u32,
    /// Item ID entry
    id_entry: gtk::Entry,
    /// Source type selector
    source_combo: gtk::ComboBoxText,
    /// Stack for source-specific widgets
    source_stack: gtk::Stack,
    /// Command source widgets
    command_entry: gtk::Entry,
    command_interval: gtk::SpinButton,
    /// File source widgets
    file_entry: gtk::Entry,
    file_debounce: gtk::SpinButton,
    /// Socket source widgets
    socket_entry: gtk::Entry,
    /// Fifo source widgets
    fifo_entry: gtk::Entry,
    /// D-Bus source widgets
    dbus_bus_combo: gtk::ComboBoxText,
    dbus_path_entry: gtk::Entry,
    dbus_interface_entry: gtk::Entry,
    dbus_signal_entry: gtk::Entry,
    /// Format entry
    format_entry: gtk::Entry,
}

impl ConfigDialog {
    /// Create and show the configuration dialog
    pub fn run(parent: &gtk::Window, config: &Config) -> DialogResult {
        let dialog = gtk::Dialog::with_buttons(
            Some("Richmon Configuration"),
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[
                ("Cancel", gtk::ResponseType::Cancel),
                ("OK", gtk::ResponseType::Ok),
            ],
        );

        dialog.set_default_size(600, 500);

        let config_ref = Rc::new(RefCell::new(config.clone()));
        let notebook = gtk::Notebook::new();
        notebook.set_scrollable(true);

        let item_pages = Rc::new(RefCell::new(Vec::new()));

        // Create pages for existing items
        for item in &config.items {
            Self::add_item_page(&notebook, &item_pages, Some(item));
        }

        // Add page button
        let add_button_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let add_button = gtk::Button::with_label("+ Add Item");
        add_button_box.set_halign(gtk::Align::Center);
        add_button_box.pack_start(&add_button, false, false, 0);

        {
            let notebook = notebook.clone();
            let item_pages = item_pages.clone();
            add_button.connect_clicked(move |_| {
                Self::add_item_page(&notebook, &item_pages, None);
            });
        }

        // Remove button (removes current page)
        let remove_button = gtk::Button::with_label("- Remove Current Item");
        add_button_box.pack_start(&remove_button, false, false, 0);

        {
            let notebook = notebook.clone();
            let item_pages = item_pages.clone();
            remove_button.connect_clicked(move |_| {
                let current_page = notebook.current_page();
                if let Some(page_num) = current_page {
                    // Find and remove the page
                    let mut pages = item_pages.borrow_mut();
                    if let Some(pos) = pages.iter().position(|p| p.page_index == page_num) {
                        pages.remove(pos);
                        notebook.remove_page(Some(page_num));

                        // Update remaining page indices
                        for page in pages.iter_mut() {
                            if page.page_index > page_num {
                                page.page_index -= 1;
                            }
                        }
                    }
                }
            });
        }

        // Global settings page
        let global_page = Self::create_global_page(&config_ref);
        notebook.append_page(&global_page, Some(&gtk::Label::new(Some("Global"))));

        // Main layout
        let content_area = dialog.content_area();
        content_area.set_spacing(12);
        content_area.set_margin(12);
        content_area.pack_start(&notebook, true, true, 0);
        content_area.pack_start(&add_button_box, false, false, 0);

        dialog.show_all();

        // Run dialog and collect result
        let response = dialog.run();
        let result = if response == gtk::ResponseType::Ok {
            // Collect configuration from UI
            let mut new_config = config_ref.borrow().clone();
            new_config.items.clear();

            for page in item_pages.borrow().iter() {
                if let Some(item) = page.get_item() {
                    new_config.items.push(item);
                }
            }

            DialogResult::Save(new_config)
        } else {
            DialogResult::Cancel
        };

        dialog.close();
        result
    }

    /// Create a new item page
    fn add_item_page(notebook: &gtk::Notebook, pages: &Rc<RefCell<Vec<ItemPage>>>, item: Option<&MonitorItem>) {
        let page = ItemPage::new(item);
        let label = gtk::Label::new(Some(&format!("Item {}", pages.borrow().len() + 1)));

        let container = page.build_ui();
        let page_index = notebook.append_page(&container, Some(&label));

        let mut page_with_index = page;
        page_with_index.page_index = page_index;

        pages.borrow_mut().push(page_with_index);
        notebook.show_all();
        notebook.set_current_page(Some(page_index));
    }

    /// Create global settings page
    fn create_global_page(config: &Rc<RefCell<Config>>) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
        page.set_margin(12);

        // Use label checkbox
        let use_label_check = gtk::CheckButton::with_label("Show Label");
        use_label_check.set_active(config.borrow().use_label);

        // Label text entry
        let label_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let label_label = gtk::Label::new(Some("Label Text:"));
        label_label.set_halign(gtk::Align::Start);
        let label_entry = gtk::Entry::new();
        label_entry.set_text(&config.borrow().label);
        label_entry.set_hexpand(true);
        label_box.pack_start(&label_label, false, false, 0);
        label_box.pack_start(&label_entry, true, true, 0);

        // Font chooser
        let font_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let font_label = gtk::Label::new(Some("Font:"));
        font_label.set_halign(gtk::Align::Start);
        let font_button = gtk::FontButton::new();
        if let Some(ref font) = config.borrow().font {
            font_button.set_font(font);
        }
        font_button.set_hexpand(true);
        font_box.pack_start(&font_label, false, false, 0);
        font_box.pack_start(&font_button, true, true, 0);

        // Single row checkbox
        let single_row_check = gtk::CheckButton::with_label("Force Single Row Layout");
        single_row_check.set_active(config.borrow().single_row);

        page.pack_start(&use_label_check, false, false, 0);
        page.pack_start(&label_box, false, false, 0);
        page.pack_start(&font_box, false, false, 0);
        page.pack_start(&single_row_check, false, false, 0);

        // Connect signals to update config
        {
            let config = config.clone();
            use_label_check.connect_toggled(move |check| {
                config.borrow_mut().use_label = check.is_active();
            });
        }

        {
            let config = config.clone();
            label_entry.connect_changed(move |entry| {
                config.borrow_mut().label = entry.text().to_string();
            });
        }

        {
            let config = config.clone();
            font_button.connect_font_set(move |button| {
                if let Some(font_name) = button.font() {
                    config.borrow_mut().font = Some(font_name.to_string());
                }
            });
        }

        {
            let config = config.clone();
            single_row_check.connect_toggled(move |check| {
                config.borrow_mut().single_row = check.is_active();
            });
        }

        page
    }
}

impl ItemPage {
    /// Create a new item page
    fn new(item: Option<&MonitorItem>) -> Self {
        // Source type combo
        let source_combo = gtk::ComboBoxText::new();
        source_combo.append(Some("command"), "Command");
        source_combo.append(Some("file"), "File");
        source_combo.append(Some("socket"), "Unix Socket");
        source_combo.append(Some("fifo"), "Named Pipe (FIFO)");
        source_combo.append(Some("dbus"), "D-Bus Signal");

        // Command widgets
        let command_entry = gtk::Entry::new();
        command_entry.set_placeholder_text(Some("Command to execute"));
        let command_interval = gtk::SpinButton::with_range(100.0, 3600000.0, 100.0);
        command_interval.set_value(30000.0);

        // File widgets
        let file_entry = gtk::Entry::new();
        file_entry.set_placeholder_text(Some("/path/to/file"));
        let file_debounce = gtk::SpinButton::with_range(0.0, 10000.0, 10.0);
        file_debounce.set_value(100.0);

        // Socket widgets
        let socket_entry = gtk::Entry::new();
        socket_entry.set_placeholder_text(Some("/path/to/socket"));

        // Fifo widgets
        let fifo_entry = gtk::Entry::new();
        fifo_entry.set_placeholder_text(Some("/path/to/fifo"));

        // D-Bus widgets
        let dbus_bus_combo = gtk::ComboBoxText::new();
        dbus_bus_combo.append(Some("session"), "Session Bus");
        dbus_bus_combo.append(Some("system"), "System Bus");
        dbus_bus_combo.set_active_id(Some("session"));

        let dbus_path_entry = gtk::Entry::new();
        dbus_path_entry.set_placeholder_text(Some("/org/example/Object"));

        let dbus_interface_entry = gtk::Entry::new();
        dbus_interface_entry.set_placeholder_text(Some("org.example.Interface"));

        let dbus_signal_entry = gtk::Entry::new();
        dbus_signal_entry.set_placeholder_text(Some("SignalName"));

        // ID and format
        let id_entry = gtk::Entry::new();
        id_entry.set_placeholder_text(Some("unique_id"));

        let format_entry = gtk::Entry::new();
        format_entry.set_placeholder_text(Some("Optional format string"));

        // Source stack (switched based on source type)
        let source_stack = gtk::Stack::new();

        // Load from item if provided
        if let Some(item) = item {
            id_entry.set_text(&item.id);

            if let Some(ref fmt) = item.format {
                format_entry.set_text(fmt);
            }

            match &item.source {
                DataSource::Command { command, interval_ms } => {
                    source_combo.set_active_id(Some("command"));
                    command_entry.set_text(command);
                    command_interval.set_value(*interval_ms as f64);
                }
                DataSource::File { path, debounce_ms } => {
                    source_combo.set_active_id(Some("file"));
                    file_entry.set_text(path);
                    file_debounce.set_value(*debounce_ms as f64);
                }
                DataSource::Socket { path } => {
                    source_combo.set_active_id(Some("socket"));
                    socket_entry.set_text(path);
                }
                DataSource::Fifo { path } => {
                    source_combo.set_active_id(Some("fifo"));
                    fifo_entry.set_text(path);
                }
                DataSource::Dbus { bus, path, interface, signal } => {
                    source_combo.set_active_id(Some("dbus"));
                    dbus_bus_combo.set_active_id(Some(bus));
                    dbus_path_entry.set_text(path);
                    dbus_interface_entry.set_text(interface);
                    dbus_signal_entry.set_text(signal);
                }
                DataSource::Post { .. } => {
                    // Post monitors are configured via JSON - no GUI editor yet
                    // Default to command view as placeholder
                    source_combo.set_active_id(Some("command"));
                }
            }
        } else {
            // Default to command
            source_combo.set_active_id(Some("command"));
        }

        ItemPage {
            page_index: 0,
            id_entry,
            source_combo,
            source_stack,
            command_entry,
            command_interval,
            file_entry,
            file_debounce,
            socket_entry,
            fifo_entry,
            dbus_bus_combo,
            dbus_path_entry,
            dbus_interface_entry,
            dbus_signal_entry,
            format_entry,
        }
    }

    /// Build the UI for this page
    fn build_ui(&self) -> gtk::Box {
        let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
        page.set_margin(12);

        // ID field
        let id_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let id_label = gtk::Label::new(Some("Item ID:"));
        id_label.set_halign(gtk::Align::Start);
        id_label.set_width_chars(15);
        id_box.pack_start(&id_label, false, false, 0);
        id_box.pack_start(&self.id_entry, true, true, 0);
        page.pack_start(&id_box, false, false, 0);

        // Source type selector
        let source_type_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let source_type_label = gtk::Label::new(Some("Source Type:"));
        source_type_label.set_halign(gtk::Align::Start);
        source_type_label.set_width_chars(15);
        source_type_box.pack_start(&source_type_label, false, false, 0);
        source_type_box.pack_start(&self.source_combo, true, true, 0);
        page.pack_start(&source_type_box, false, false, 0);

        // Command source UI
        let command_page = self.build_command_ui();
        self.source_stack.add_named(&command_page, "command");

        // File source UI
        let file_page = self.build_file_ui();
        self.source_stack.add_named(&file_page, "file");

        // Socket source UI
        let socket_page = self.build_socket_ui();
        self.source_stack.add_named(&socket_page, "socket");

        // Fifo source UI
        let fifo_page = self.build_fifo_ui();
        self.source_stack.add_named(&fifo_page, "fifo");

        // D-Bus source UI
        let dbus_page = self.build_dbus_ui();
        self.source_stack.add_named(&dbus_page, "dbus");

        // Set initial visible child
        if let Some(id) = self.source_combo.active_id() {
            self.source_stack.set_visible_child_name(&id);
        }

        // Connect source type change to stack
        {
            let stack = self.source_stack.clone();
            self.source_combo.connect_changed(move |combo| {
                if let Some(id) = combo.active_id() {
                    stack.set_visible_child_name(&id);
                }
            });
        }

        page.pack_start(&self.source_stack, true, true, 0);

        // Format field
        let format_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let format_label = gtk::Label::new(Some("Format:"));
        format_label.set_halign(gtk::Align::Start);
        format_label.set_width_chars(15);
        format_box.pack_start(&format_label, false, false, 0);
        format_box.pack_start(&self.format_entry, true, true, 0);
        page.pack_start(&format_box, false, false, 0);

        page
    }

    /// Build command source UI
    fn build_command_ui(&self) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let cmd_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let cmd_label = gtk::Label::new(Some("Command:"));
        cmd_label.set_halign(gtk::Align::Start);
        cmd_label.set_width_chars(15);
        cmd_box.pack_start(&cmd_label, false, false, 0);
        cmd_box.pack_start(&self.command_entry, true, true, 0);

        let interval_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let interval_label = gtk::Label::new(Some("Interval (ms):"));
        interval_label.set_halign(gtk::Align::Start);
        interval_label.set_width_chars(15);
        interval_box.pack_start(&interval_label, false, false, 0);
        interval_box.pack_start(&self.command_interval, true, true, 0);

        box_.pack_start(&cmd_box, false, false, 0);
        box_.pack_start(&interval_box, false, false, 0);

        box_
    }

    /// Build file source UI
    fn build_file_ui(&self) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let file_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let file_label = gtk::Label::new(Some("File Path:"));
        file_label.set_halign(gtk::Align::Start);
        file_label.set_width_chars(15);
        file_box.pack_start(&file_label, false, false, 0);
        file_box.pack_start(&self.file_entry, true, true, 0);

        let debounce_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let debounce_label = gtk::Label::new(Some("Debounce (ms):"));
        debounce_label.set_halign(gtk::Align::Start);
        debounce_label.set_width_chars(15);
        debounce_box.pack_start(&debounce_label, false, false, 0);
        debounce_box.pack_start(&self.file_debounce, true, true, 0);

        box_.pack_start(&file_box, false, false, 0);
        box_.pack_start(&debounce_box, false, false, 0);

        box_
    }

    /// Build socket source UI
    fn build_socket_ui(&self) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let socket_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let socket_label = gtk::Label::new(Some("Socket Path:"));
        socket_label.set_halign(gtk::Align::Start);
        socket_label.set_width_chars(15);
        socket_box.pack_start(&socket_label, false, false, 0);
        socket_box.pack_start(&self.socket_entry, true, true, 0);

        box_.pack_start(&socket_box, false, false, 0);

        box_
    }

    /// Build fifo source UI
    fn build_fifo_ui(&self) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let fifo_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let fifo_label = gtk::Label::new(Some("FIFO Path:"));
        fifo_label.set_halign(gtk::Align::Start);
        fifo_label.set_width_chars(15);
        fifo_box.pack_start(&fifo_label, false, false, 0);
        fifo_box.pack_start(&self.fifo_entry, true, true, 0);

        box_.pack_start(&fifo_box, false, false, 0);

        box_
    }

    /// Build D-Bus source UI
    fn build_dbus_ui(&self) -> gtk::Box {
        let box_ = gtk::Box::new(gtk::Orientation::Vertical, 6);

        let bus_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let bus_label = gtk::Label::new(Some("Bus:"));
        bus_label.set_halign(gtk::Align::Start);
        bus_label.set_width_chars(15);
        bus_box.pack_start(&bus_label, false, false, 0);
        bus_box.pack_start(&self.dbus_bus_combo, true, true, 0);

        let path_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let path_label = gtk::Label::new(Some("Object Path:"));
        path_label.set_halign(gtk::Align::Start);
        path_label.set_width_chars(15);
        path_box.pack_start(&path_label, false, false, 0);
        path_box.pack_start(&self.dbus_path_entry, true, true, 0);

        let interface_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let interface_label = gtk::Label::new(Some("Interface:"));
        interface_label.set_halign(gtk::Align::Start);
        interface_label.set_width_chars(15);
        interface_box.pack_start(&interface_label, false, false, 0);
        interface_box.pack_start(&self.dbus_interface_entry, true, true, 0);

        let signal_box = gtk::Box::new(gtk::Orientation::Horizontal, 6);
        let signal_label = gtk::Label::new(Some("Signal Name:"));
        signal_label.set_halign(gtk::Align::Start);
        signal_label.set_width_chars(15);
        signal_box.pack_start(&signal_label, false, false, 0);
        signal_box.pack_start(&self.dbus_signal_entry, true, true, 0);

        box_.pack_start(&bus_box, false, false, 0);
        box_.pack_start(&path_box, false, false, 0);
        box_.pack_start(&interface_box, false, false, 0);
        box_.pack_start(&signal_box, false, false, 0);

        box_
    }

    /// Extract MonitorItem from current UI state
    fn get_item(&self) -> Option<MonitorItem> {
        let id = self.id_entry.text().to_string();
        if id.is_empty() {
            return None;
        }

        let source_type = self.source_combo.active_id()?;

        let source = match source_type.as_str() {
            "command" => {
                let command = self.command_entry.text().to_string();
                if command.is_empty() {
                    return None;
                }
                DataSource::Command {
                    command,
                    interval_ms: self.command_interval.value() as u32,
                }
            }
            "file" => {
                let path = self.file_entry.text().to_string();
                if path.is_empty() {
                    return None;
                }
                DataSource::File {
                    path,
                    debounce_ms: self.file_debounce.value() as u32,
                }
            }
            "socket" => {
                let path = self.socket_entry.text().to_string();
                if path.is_empty() {
                    return None;
                }
                DataSource::Socket { path }
            }
            "fifo" => {
                let path = self.fifo_entry.text().to_string();
                if path.is_empty() {
                    return None;
                }
                DataSource::Fifo { path }
            }
            "dbus" => {
                let bus = self.dbus_bus_combo.active_id()?.to_string();
                let path = self.dbus_path_entry.text().to_string();
                let interface = self.dbus_interface_entry.text().to_string();
                let signal = self.dbus_signal_entry.text().to_string();

                if path.is_empty() || interface.is_empty() || signal.is_empty() {
                    return None;
                }

                DataSource::Dbus { bus, path, interface, signal }
            }
            _ => return None,
        };

        let format_text = self.format_entry.text().to_string();
        let format = if format_text.is_empty() {
            None
        } else {
            Some(format_text)
        };

        Some(MonitorItem { id, source, format })
    }
}
