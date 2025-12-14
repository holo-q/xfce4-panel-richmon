//! Hover popover for rich detail display
//!
//! Shows a GtkPopover on mouse hover with configurable delay.
//! Popover can contain text, images, icons, and progress bars.

use gtk::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::output::{PopoverDef, PopoverElement};

/// Popover controller
///
/// Manages popover display with hover delay. The popover is shown
/// when the mouse enters the target widget and stays for the delay period.
pub struct PopoverController {
    /// The GtkPopover widget
    popover: gtk::Popover,
    /// Hover delay timer ID
    timer_id: Rc<RefCell<Option<glib::SourceId>>>,
    /// Whether mouse is currently over the widget
    is_hovering: Rc<RefCell<bool>>,
}

impl PopoverController {
    /// Create a new popover controller attached to a widget
    ///
    /// # Arguments
    /// * `parent` - The widget the popover is attached to
    /// * `def` - The popover definition
    pub fn new(parent: &impl IsA<gtk::Widget>, def: &PopoverDef) -> Self {
        let popover = gtk::Popover::new(Some(parent));

        // Set size hints if specified
        if let Some(width) = def.width {
            popover.set_size_request(width, -1);
        }
        if let Some(height) = def.height {
            let current_width = popover.size_request().0;
            popover.set_size_request(current_width, height);
        }

        // Build popover content
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content_box.set_margin_start(8);
        content_box.set_margin_end(8);
        content_box.set_margin_top(8);
        content_box.set_margin_bottom(8);

        for element in &def.content {
            match element {
                PopoverElement::Text(text) => {
                    let label = gtk::Label::new(Some(text));
                    label.set_line_wrap(true);
                    label.set_xalign(0.0);
                    label.set_selectable(true);
                    content_box.pack_start(&label, false, false, 0);
                }
                PopoverElement::Image(path) => {
                    let image = gtk::Image::from_file(path);
                    content_box.pack_start(&image, false, false, 0);
                }
                PopoverElement::Icon(name) => {
                    let image = gtk::Image::from_icon_name(
                        Some(name.as_str()),
                        gtk::IconSize::Dialog,
                    );
                    content_box.pack_start(&image, false, false, 0);
                }
                PopoverElement::Bar(value) => {
                    let progress = gtk::ProgressBar::new();
                    progress.set_fraction(*value as f64 / 100.0);
                    content_box.pack_start(&progress, false, false, 0);
                }
            }
        }

        popover.add(&content_box);
        content_box.show_all();

        // Don't grab focus when shown - keeps keyboard input going to original widget
        popover.set_modal(false);

        Self {
            popover,
            timer_id: Rc::new(RefCell::new(None)),
            is_hovering: Rc::new(RefCell::new(false)),
        }
    }

    /// Connect hover events to show/hide the popover
    ///
    /// # Arguments
    /// * `widget` - The widget to watch for hover events
    /// * `delay_ms` - Delay before showing popover (in milliseconds)
    pub fn connect_hover(&self, widget: &impl IsA<gtk::Widget>, delay_ms: u32) {
        let popover = self.popover.clone();
        let timer_id = self.timer_id.clone();
        let is_hovering = self.is_hovering.clone();

        // Mouse enter - start delay timer
        let popover_enter = popover.clone();
        let timer_enter = timer_id.clone();
        let hovering_enter = is_hovering.clone();

        widget.connect_enter_notify_event(move |_, _| {
            *hovering_enter.borrow_mut() = true;

            // Cancel any existing timer
            if let Some(id) = timer_enter.borrow_mut().take() {
                id.remove();
            }

            // Start new timer
            let popover_show = popover_enter.clone();
            let hovering_check = hovering_enter.clone();

            let id = glib::timeout_add_local(
                std::time::Duration::from_millis(delay_ms as u64),
                move || {
                    // Only show if still hovering
                    if *hovering_check.borrow() {
                        popover_show.popup();
                    }
                    glib::ControlFlow::Break
                },
            );

            *timer_enter.borrow_mut() = Some(id);

            glib::Propagation::Proceed
        });

        // Mouse leave - cancel timer and hide
        let timer_leave = timer_id.clone();
        let hovering_leave = is_hovering.clone();

        widget.connect_leave_notify_event(move |_, _| {
            *hovering_leave.borrow_mut() = false;

            // Cancel timer
            if let Some(id) = timer_leave.borrow_mut().take() {
                id.remove();
            }

            // Hide popover
            popover.popdown();

            glib::Propagation::Proceed
        });
    }

    /// Update the popover content with a new definition
    ///
    /// Replaces all content in the popover.
    pub fn update(&self, def: &PopoverDef) {
        // Remove existing child
        if let Some(child) = self.popover.child() {
            self.popover.remove(&child);
        }

        // Build new content
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content_box.set_margin_start(8);
        content_box.set_margin_end(8);
        content_box.set_margin_top(8);
        content_box.set_margin_bottom(8);

        for element in &def.content {
            match element {
                PopoverElement::Text(text) => {
                    let label = gtk::Label::new(Some(text));
                    label.set_line_wrap(true);
                    label.set_xalign(0.0);
                    label.set_selectable(true);
                    content_box.pack_start(&label, false, false, 0);
                }
                PopoverElement::Image(path) => {
                    let image = gtk::Image::from_file(path);
                    content_box.pack_start(&image, false, false, 0);
                }
                PopoverElement::Icon(name) => {
                    let image = gtk::Image::from_icon_name(
                        Some(name.as_str()),
                        gtk::IconSize::Dialog,
                    );
                    content_box.pack_start(&image, false, false, 0);
                }
                PopoverElement::Bar(value) => {
                    let progress = gtk::ProgressBar::new();
                    progress.set_fraction(*value as f64 / 100.0);
                    content_box.pack_start(&progress, false, false, 0);
                }
            }
        }

        self.popover.add(&content_box);
        content_box.show_all();

        // Update size hints
        if let Some(width) = def.width {
            self.popover.set_size_request(width, -1);
        }
        if let Some(height) = def.height {
            let current_width = self.popover.size_request().0;
            self.popover.set_size_request(current_width, height);
        }
    }

    /// Show the popover immediately (bypassing delay)
    pub fn show(&self) {
        self.popover.popup();
    }

    /// Hide the popover
    pub fn hide(&self) {
        self.popover.popdown();
    }

    /// Get a reference to the underlying GtkPopover
    pub fn widget(&self) -> &gtk::Popover {
        &self.popover
    }
}

impl Drop for PopoverController {
    fn drop(&mut self) {
        // Cancel any pending timer
        if let Some(id) = self.timer_id.borrow_mut().take() {
            id.remove();
        }
    }
}
