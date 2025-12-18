//! Main panel widget
//!
//! Renders parsed output as GTK widgets in the panel.

use gtk::prelude::*;
use pango::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::app::AppState;
use crate::output::{ParsedOutput, MenuDef, PopoverDef, PopoverElement};
use crate::exec::CommandRunner;
use crate::ui::{ContextMenu, PopoverController};

/// Main panel widget containing all display elements
pub struct PanelWidget {
    /// Outer container (event box for click handling)
    event_box: gtk::EventBox,
    /// Main box container
    main_box: gtk::Box,
    /// Optional label
    label: gtk::Label,
    /// Content box (holds text, image, bar)
    content_box: gtk::Box,
    /// Text value label (used when no groups defined)
    value_label: gtk::Label,
    /// Group box containers (one per group, contains individual item labels)
    group_boxes: Vec<gtk::Box>,
    /// Group popovers (one per group, shows member details on hover)
    group_popovers: Vec<PopoverController>,
    /// Image widget
    image: gtk::Image,
    /// Progress bar
    progress_bar: gtk::ProgressBar,
    /// Current click command (shared with click handler)
    click_cmd: Rc<RefCell<Option<String>>>,
    /// Current context menu definition (shared with click handler)
    menu_def: Rc<RefCell<Option<MenuDef>>>,
    /// CSS provider for dynamic styles
    css_provider: gtk::CssProvider,
    /// Current popover definition (shared for updates)
    popover_def: Rc<RefCell<Option<PopoverDef>>>,
    /// Popover controller (created on first popover definition)
    popover_controller: Rc<RefCell<Option<PopoverController>>>,
    /// Font attributes from config (must be re-applied after set_markup)
    font_attrs: Option<pango::AttrList>,
}

impl PanelWidget {
    /// Create a new panel widget
    #[tracing::instrument(skip(state))]
    pub fn new(state: &AppState) -> Self {
        // Create widgets
        let event_box = gtk::EventBox::new();
        event_box.style_context().add_class("richmon_plugin");

        let main_box = gtk::Box::new(state.orientation, 0);
        main_box.style_context().add_class("richmon_container");

        let label = gtk::Label::new(Some(&state.config.label));
        label.style_context().add_class("richmon_label");
        if !state.config.use_label {
            label.set_visible(false);
        }

        let content_box = gtk::Box::new(state.orientation, 2);
        content_box.style_context().add_class("richmon_content");

        let value_label = gtk::Label::new(None);
        value_label.style_context().add_class("richmon_value");
        value_label.set_use_markup(true);

        // Font via CSS (pango markup doesn't reliably override in panel context)
        // CSS font-family on widget class is the reliable approach (learned from richspace)
        let font_attrs = None; // Kept for struct compatibility, CSS handles font now

        let image = gtk::Image::new();
        image.style_context().add_class("richmon_image");

        let progress_bar = gtk::ProgressBar::new();
        progress_bar.style_context().add_class("richmon_progressbar");
        progress_bar.set_orientation(match state.orientation {
            gtk::Orientation::Horizontal => gtk::Orientation::Vertical,
            _ => gtk::Orientation::Horizontal,
        });

        // CSS provider for dynamic styles
        let css_provider = gtk::CssProvider::new();

        // Assemble widget hierarchy
        // NOTE: Don't pack image/progress_bar here - they take space even when hidden.
        // Pack them dynamically when content arrives.
        content_box.pack_start(&value_label, false, false, 0);

        main_box.pack_start(&label, false, false, 0);
        main_box.pack_start(&content_box, false, false, 0);

        event_box.add(&main_box);

        // Hide elements by default until we have content
        // NOTE: set_visible(false) alone doesn't work for progress bar - it still takes 4px!
        // Must use set_no_show_all(true) + hide() to fully remove from layout.
        image.set_no_show_all(true);
        image.hide();
        progress_bar.set_no_show_all(true);
        progress_bar.hide();

        // Shared state for click handlers (interior mutability needed for callbacks)
        let click_cmd = Rc::new(RefCell::new(None));
        let menu_def = Rc::new(RefCell::new(None));
        let popover_def = Rc::new(RefCell::new(None));
        let popover_controller = Rc::new(RefCell::new(None));

        let widget = PanelWidget {
            event_box: event_box.clone(),
            main_box,
            label,
            content_box,
            value_label,
            group_boxes: Vec::new(),
            group_popovers: Vec::new(),
            image,
            progress_bar,
            click_cmd: click_cmd.clone(),
            menu_def: menu_def.clone(),
            css_provider,
            popover_def,
            popover_controller,
            font_attrs,
        };

        // Connect click handler with shared state
        widget.setup_click_handler(click_cmd, menu_def);

        // Apply font CSS from config (more reliable than pango markup in panel)
        widget.apply_font_css(state);

        widget
    }

    /// Generate and apply CSS for font configuration
    ///
    /// GTK CSS font-family on widget class reliably overrides fonts in panel context,
    /// whereas pango markup `<span font='...'>` does not. Learned from richspace.
    ///
    /// HACK: Hardcoded size calculation to fit panel. The proper solution would be
    /// CSS cascade that respects panel constraints, but GTK/XFCE panel doesn't
    /// expose this cleanly. min-height:0 alone doesn't work - font must be explicitly
    /// sized to fit. Formula: (panel_px - 4) * 0.75 → pt
    #[tracing::instrument(skip(self, state))]
    pub fn apply_font_css(&self, state: &AppState) {
        // HACK: Hardcoded size calc - see doc comment above
        let max_pt = ((state.size - 4) as f64 * 0.75).max(6.0);

        let mut css = String::from(".richmon_value {\n");

        // Apply font from config, capping size to fit panel
        // Use monospace fallback after icon font for consistent number/text rendering
        if let Some(ref font) = state.config.font {
            let font_desc = pango::FontDescription::from_string(font);
            if let Some(fam) = font_desc.family() {
                // Font stack: configured font (icons) → monospace fallback for text
                css.push_str(&format!("    font-family: \"{}\", \"JetBrains Mono\", \"Fira Code\", monospace;\n", fam));
            }
            let size = font_desc.size();
            let size_pt = if size > 0 {
                (size as f64 / pango::SCALE as f64).min(max_pt)
            } else {
                max_pt
            };
            css.push_str(&format!("    font-size: {:.1}pt;\n", size_pt));
        } else {
            // No font configured - default to monospace
            css.push_str("    font-family: \"JetBrains Mono\", \"Fira Code\", monospace;\n");
            css.push_str(&format!("    font-size: {:.1}pt;\n", max_pt));
        }

        // Reset GTK label defaults
        // NOTE: Do NOT set margin here - we use set_margin_end() per-label for group spacing
        css.push_str("    min-height: 0;\n");
        css.push_str("    min-width: 0;\n");
        css.push_str("    padding: 0;\n");
        css.push_str("}\n");

        tracing::info!("Applying font CSS: {}", css.replace('\n', " "));
        self.apply_css(&css);
    }

    /// Get the container widget to add to the panel
    #[tracing::instrument(skip(self))]
    pub fn container(&self) -> &gtk::EventBox {
        &self.event_box
    }

    /// Set orientation
    #[tracing::instrument(skip(self))]
    pub fn set_orientation(&self, orientation: gtk::Orientation) {
        self.main_box.set_orientation(orientation);
        self.content_box.set_orientation(orientation);

        // Progress bar is perpendicular to panel orientation
        self.progress_bar.set_orientation(match orientation {
            gtk::Orientation::Horizontal => gtk::Orientation::Vertical,
            _ => gtk::Orientation::Horizontal,
        });
    }

    /// Render all items from state
    ///
    /// If groups are defined in config, renders items by group order with proper pixel
    /// spacing between groups. Monitors not in any group are hidden.
    /// If no groups defined, falls back to rendering all items in order.
    #[tracing::instrument(skip_all)]
    pub fn render_all(&mut self, state: &AppState) {
        let mut combined_tooltip = String::new();

        // Clear shared state for each render
        *self.click_cmd.borrow_mut() = None;
        *self.menu_def.borrow_mut() = None;

        // Helper to process an item's output
        let process_item = |item_id: &str, item_outputs: &std::collections::HashMap<String, ParsedOutput>,
                            combined_tooltip: &mut String, click_cmd: &Rc<RefCell<Option<String>>>,
                            menu_def: &Rc<RefCell<Option<MenuDef>>>| -> Option<String> {
            let output = item_outputs.get(item_id)?;

            // Collect tooltip
            if let Some(ref tooltip) = output.tooltip {
                if !combined_tooltip.is_empty() {
                    combined_tooltip.push_str("\n────────────\n");
                }
                combined_tooltip.push_str(tooltip);
            }

            // Capture first click command
            if click_cmd.borrow().is_none() {
                *click_cmd.borrow_mut() = output.txtclick_cmd.clone()
                    .or_else(|| output.click_cmd.clone())
                    .or_else(|| output.iconclick_cmd.clone());
            }

            // Capture first menu definition
            if menu_def.borrow().is_none() {
                *menu_def.borrow_mut() = output.menu.clone();
            }

            output.text.clone()
        };

        // Determine render order: use groups if defined, otherwise fall back to items order
        let has_groups = !state.config.groups.is_empty();

        if has_groups {
            // Per-group box containers with individual item labels inside
            // GTK/Pango normalizes font metrics within a container - separate labels in the
            // same parent box render icons at consistent sizes, unlike labels in different containers
            self.value_label.set_visible(false);

            // Recreate group boxes if count changed
            if self.group_boxes.len() != state.config.groups.len() {
                for box_widget in self.group_boxes.drain(..) {
                    self.content_box.remove(&box_widget);
                }
                self.group_popovers.clear();

                // Create fresh box for each group
                for _ in 0..state.config.groups.len() {
                    let group_box = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                    group_box.style_context().add_class("richmon_group");
                    self.content_box.pack_start(&group_box, false, false, 0);
                    group_box.show();
                    self.group_boxes.push(group_box);
                }
            }

            // Render each group
            for (group_idx, group) in state.config.groups.iter().enumerate() {
                let group_box = &self.group_boxes[group_idx];

                // Clear existing children
                for child in group_box.children() {
                    group_box.remove(&child);
                }

                // Create individual labels for each item in this group
                for member_id in &group.members {
                    process_item(
                        member_id,
                        &state.item_outputs,
                        &mut combined_tooltip,
                        &self.click_cmd,
                        &self.menu_def,
                    );

                    if let Some(output) = state.item_outputs.get(member_id) {
                        if let Some(ref text) = output.text {
                            let label = gtk::Label::new(None);
                            label.style_context().add_class("richmon_value");
                            label.set_use_markup(true);
                            label.set_markup(text);
                            group_box.pack_start(&label, false, false, 0);
                            label.show();
                        }
                    }
                }

                // Set group spacing via margin on the group box
                group_box.set_margin_end(group.spacing as i32);
            }

            tracing::info!(
                "Rendered {} groups with per-group box containers",
                state.config.groups.len()
            );

        } else {
            // No groups defined - render all items in config order (legacy behavior)
            // Hide group boxes, use single value_label
            for group_box in &self.group_boxes {
                group_box.set_visible(false);
            }
            self.value_label.set_visible(true);

            let mut combined_text = String::new();
            for item in &state.config.items {
                if let Some(text) = process_item(
                    &item.id,
                    &state.item_outputs,
                    &mut combined_tooltip,
                    &self.click_cmd,
                    &self.menu_def,
                ) {
                    if !combined_text.is_empty() {
                        combined_text.push(' ');
                    }
                    combined_text.push_str(&text);
                }
            }

            // Set text on value_label
            if combined_text.is_empty() {
                tracing::warn!("No text to display");
                self.value_label.set_text("—");
            } else {
                tracing::info!("Setting markup (no groups): {}", combined_text);
                self.value_label.set_markup(&combined_text);
            }
        }

        // Handle image/icon from first item that has one
        for item in &state.config.items {
            if let Some(output) = state.item_outputs.get(&item.id) {
                if self.image.pixbuf().is_none() {
                    if let Some(ref path) = output.image {
                        self.image.set_from_file(Some(path));
                        if self.image.parent().is_none() {
                            self.content_box.pack_start(&self.image, false, false, 0);
                            self.content_box.reorder_child(&self.image, 0);
                        }
                        self.image.show();
                        break;
                    } else if let Some(ref icon) = output.icon {
                        self.image.set_from_icon_name(Some(icon), gtk::IconSize::Button);
                        if self.image.parent().is_none() {
                            self.content_box.pack_start(&self.image, false, false, 0);
                            self.content_box.reorder_child(&self.image, 0);
                        }
                        self.image.show();
                        break;
                    }
                }
            }
        }

        // Handle progress bar from first item that has one
        if !self.progress_bar.is_visible() {
            for item in &state.config.items {
                if let Some(output) = state.item_outputs.get(&item.id) {
                    if let Some(value) = output.bar {
                        self.progress_bar.set_fraction(value as f64 / 100.0);
                        if self.progress_bar.parent().is_none() {
                            self.content_box.pack_end(&self.progress_bar, false, false, 0);
                        }
                        self.progress_bar.show();
                        break;
                    }
                }
            }
        }

        // Handle popover from first item that has one (legacy single-popover behavior)
        // TODO: This is superseded by per-group popovers - remove once group popovers are stable
        if self.popover_def.borrow().is_none() {
            for item in &state.config.items {
                if let Some(output) = state.item_outputs.get(&item.id) {
                    if let Some(ref popover) = output.popover {
                        *self.popover_def.borrow_mut() = Some(popover.clone());
                        if self.popover_controller.borrow().is_none() {
                            let controller = PopoverController::new(&self.event_box, Some(popover));
                            controller.connect_hover(&self.event_box);
                            *self.popover_controller.borrow_mut() = Some(controller);
                        } else if let Some(ref controller) = *self.popover_controller.borrow() {
                            controller.update(popover);
                        }
                        break;
                    }
                }
            }
        }

        // Apply CSS from all items
        for item in &state.config.items {
            if let Some(output) = state.item_outputs.get(&item.id) {
                if let Some(ref css) = output.css {
                    self.apply_css(css);
                }
            }
        }

        // Display combined tooltip or default
        if !combined_tooltip.is_empty() {
            self.event_box.set_tooltip_markup(Some(&combined_tooltip));
        } else if state.config.use_label {
            self.event_box.set_tooltip_text(Some(&state.config.label));
        }

        // Update cursor based on clickability or menu availability
        let has_interaction = self.click_cmd.borrow().is_some() || self.menu_def.borrow().is_some();
        if has_interaction {
            if let Some(window) = self.event_box.window() {
                window.set_cursor(gdk::Cursor::from_name(&window.display(), "pointer").as_ref());
            }
        }
    }

    /// Render single parsed output (legacy compatibility)
    #[tracing::instrument(skip_all)]
    pub fn render(&mut self, output: &ParsedOutput, _state: &AppState) {
        // Text (font handled by CSS in apply_font_css)
        if let Some(ref text) = output.text {
            self.value_label.set_markup(text);
            self.value_label.set_visible(true);
        } else {
            self.value_label.set_visible(false);
        }

        // Image
        if let Some(ref path) = output.image {
            self.image.set_from_file(Some(path));
            if self.image.parent().is_none() {
                self.content_box.pack_start(&self.image, false, false, 0);
                self.content_box.reorder_child(&self.image, 0);
            }
            self.image.show();
        } else if let Some(ref icon) = output.icon {
            self.image.set_from_icon_name(Some(icon), gtk::IconSize::Button);
            if self.image.parent().is_none() {
                self.content_box.pack_start(&self.image, false, false, 0);
                self.content_box.reorder_child(&self.image, 0);
            }
            self.image.show();
        } else {
            self.image.hide();
        }

        // Progress bar
        if let Some(value) = output.bar {
            self.progress_bar.set_fraction(value as f64 / 100.0);
            if self.progress_bar.parent().is_none() {
                self.content_box.pack_end(&self.progress_bar, false, false, 0);
            }
            self.progress_bar.show();
        } else {
            self.progress_bar.hide();
        }

        // Tooltip
        if let Some(ref tooltip) = output.tooltip {
            self.event_box.set_tooltip_markup(Some(tooltip));
        }

        // Click command
        *self.click_cmd.borrow_mut() = output.txtclick_cmd.clone()
            .or_else(|| output.click_cmd.clone())
            .or_else(|| output.iconclick_cmd.clone());

        // Context menu
        *self.menu_def.borrow_mut() = output.menu.clone();

        // CSS
        if let Some(ref css) = output.css {
            self.apply_css(css);
        }
    }

    /// Apply CSS styles
    #[tracing::instrument(skip(self))]
    fn apply_css(&self, css: &str) {
        if let Err(e) = self.css_provider.load_from_data(css.as_bytes()) {
            eprintln!("richmon: CSS error: {}", e);
            return;
        }

        gtk::StyleContext::add_provider_for_screen(
            &gdk::Screen::default().unwrap(),
            &self.css_provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }

    /// Set up click event handler
    ///
    /// Handles both left-click (command execution) and right-click (context menu).
    /// Uses Rc<RefCell<>> for interior mutability since GTK callbacks can't capture mut refs.
    #[tracing::instrument(skip_all)]
    fn setup_click_handler(
        &self,
        click_cmd: Rc<RefCell<Option<String>>>,
        menu_def: Rc<RefCell<Option<MenuDef>>>,
    ) {
        let widget_clone = self.event_box.clone();

        self.event_box.connect_button_press_event(move |widget, event| {
            match event.button() {
                1 => {
                    // Left click - execute txtclick/click/iconclick command
                    if let Some(ref cmd) = *click_cmd.borrow() {
                        CommandRunner::spawn_click(cmd);
                    }
                }
                3 => {
                    // Right click - show context menu if defined
                    if let Some(ref menu) = *menu_def.borrow() {
                        let gtk_menu = ContextMenu::build(menu, widget.upcast_ref());
                        ContextMenu::popup(&gtk_menu, event);
                    }
                }
                _ => {}
            }
            glib::Propagation::Proceed
        });
    }
}
