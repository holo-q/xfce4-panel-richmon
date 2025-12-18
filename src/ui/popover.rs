//! Hover popover for rich detail display
//!
//! Shows a GtkPopover on mouse hover with configurable delay.
//! Popover can contain text, images, icons, progress bars, and monospace content.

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
    /// Content box inside popover (for updates)
    content_box: gtk::Box,
    /// Hover delay timer ID
    timer_id: Rc<RefCell<Option<glib::SourceId>>>,
    /// Whether mouse is currently over the widget
    is_hovering: Rc<RefCell<bool>>,
    /// Configured hover delay
    delay_ms: u32,
}

impl PopoverController {
    /// Create a new popover controller attached to a widget
    ///
    /// # Arguments
    /// * `parent` - The widget the popover is attached to
    /// * `def` - The popover definition (can be None for empty popover)
    #[tracing::instrument(skip(parent))]
    pub fn new(parent: &impl IsA<gtk::Widget>, def: Option<&PopoverDef>) -> Self {
        let popover = gtk::Popover::new(Some(parent));

        // Set size hints if specified
        if let Some(d) = def {
            if let Some(width) = d.width {
                popover.set_size_request(width, -1);
            }
            if let Some(height) = d.height {
                let current_width = popover.size_request().0;
                popover.set_size_request(current_width, height);
            }
        }

        // Build popover content box
        let content_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
        content_box.set_margin_start(8);
        content_box.set_margin_end(8);
        content_box.set_margin_top(8);
        content_box.set_margin_bottom(8);

        if let Some(d) = def {
            Self::build_content(&content_box, &d.content);
        }

        popover.add(&content_box);
        content_box.show_all();

        // Don't grab focus when shown - keeps keyboard input going to original widget
        popover.set_modal(false);

        // Allow popover to escape parent window bounds (critical for panel plugins)
        // Without this, popover is clipped to the tiny panel area
        popover.set_constrain_to(gtk::PopoverConstraint::None);

        let delay_ms = def.map(|d| d.delay_ms).unwrap_or(200);

        Self {
            popover,
            content_box,
            timer_id: Rc::new(RefCell::new(None)),
            is_hovering: Rc::new(RefCell::new(false)),
            delay_ms,
        }
    }

    /// Build content from elements into a container
    #[tracing::instrument(skip(container, elements))]
    fn build_content(container: &gtk::Box, elements: &[PopoverElement]) {
        for element in elements {
            match element {
                PopoverElement::Text(text) => {
                    let label = gtk::Label::new(Some(text));
                    label.set_line_wrap(true);
                    label.set_xalign(0.0);
                    label.set_selectable(true);
                    container.pack_start(&label, false, false, 0);
                }
                PopoverElement::Markup(markup) => {
                    let label = gtk::Label::new(None);
                    label.set_markup(markup);
                    label.set_line_wrap(true);
                    label.set_xalign(0.0);
                    label.set_selectable(true);
                    label.set_use_markup(true);
                    container.pack_start(&label, false, false, 0);
                }
                PopoverElement::Mono(text) => {
                    // Monospace text for charts/tables/code
                    let label = gtk::Label::new(Some(text));
                    label.set_xalign(0.0);
                    label.set_selectable(true);
                    // Use Pango markup to set monospace font
                    label.set_markup(&format!("<tt>{}</tt>", glib::markup_escape_text(text)));
                    container.pack_start(&label, false, false, 0);
                }
                PopoverElement::Image(path) => {
                    let image = gtk::Image::from_file(path);
                    container.pack_start(&image, false, false, 0);
                }
                PopoverElement::Icon(name) => {
                    let image = gtk::Image::from_icon_name(
                        Some(name.as_str()),
                        gtk::IconSize::Dialog,
                    );
                    container.pack_start(&image, false, false, 0);
                }
                PopoverElement::Bar(value) => {
                    let progress = gtk::ProgressBar::new();
                    progress.set_fraction(*value as f64 / 100.0);
                    container.pack_start(&progress, false, false, 0);
                }
                PopoverElement::Separator => {
                    let sep = gtk::Separator::new(gtk::Orientation::Horizontal);
                    container.pack_start(&sep, false, false, 4);
                }
            }
        }
    }

    /// Connect hover events to show/hide the popover
    ///
    /// # Arguments
    /// * `widget` - The widget to watch for hover events
    #[tracing::instrument(skip(self, widget))]
    pub fn connect_hover(&self, widget: &impl IsA<gtk::Widget>) {
        // Use weak references to avoid crashes if popover is destroyed
        let popover_weak = self.popover.downgrade();
        let timer_id = self.timer_id.clone();
        let is_hovering = self.is_hovering.clone();
        let delay_ms = self.delay_ms;

        // Mouse enter - start delay timer
        let popover_enter = popover_weak.clone();
        let timer_enter = timer_id.clone();
        let hovering_enter = is_hovering.clone();

        widget.connect_enter_notify_event(move |_, _| {
            *hovering_enter.borrow_mut() = true;

            // Cancel any existing timer
            if let Some(id) = timer_enter.borrow_mut().take() {
                id.remove();
            }

            // Start new timer (only if popover still exists)
            if let Some(popover) = popover_enter.upgrade() {
                let popover_show = popover.downgrade();
                let hovering_check = hovering_enter.clone();

                let id = glib::timeout_add_local(
                    std::time::Duration::from_millis(delay_ms as u64),
                    move || {
                        // Only show if still hovering AND popover still exists
                        if *hovering_check.borrow() {
                            if let Some(p) = popover_show.upgrade() {
                                p.popup();
                            }
                        }
                        glib::ControlFlow::Break
                    },
                );

                *timer_enter.borrow_mut() = Some(id);
            }

            glib::Propagation::Proceed
        });

        // Mouse leave - cancel timer and hide
        let popover_leave = popover_weak.clone();
        let timer_leave = timer_id.clone();
        let hovering_leave = is_hovering.clone();

        widget.connect_leave_notify_event(move |_, _| {
            *hovering_leave.borrow_mut() = false;

            // Cancel timer
            if let Some(id) = timer_leave.borrow_mut().take() {
                id.remove();
            }

            // Hide popover (if it still exists)
            if let Some(popover) = popover_leave.upgrade() {
                popover.popdown();
            }

            glib::Propagation::Proceed
        });
    }

    /// Update the popover content with new elements
    ///
    /// Clears existing content and rebuilds from elements.
    #[tracing::instrument(skip(self, elements))]
    pub fn set_content(&self, elements: &[PopoverElement]) {
        // Remove existing children
        for child in self.content_box.children() {
            self.content_box.remove(&child);
        }

        // Build new content
        Self::build_content(&self.content_box, elements);
        self.content_box.show_all();
    }

    /// Update the popover content with a new definition
    ///
    /// Replaces all content in the popover.
    #[tracing::instrument(skip(self))]
    pub fn update(&self, def: &PopoverDef) {
        self.set_content(&def.content);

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
    #[tracing::instrument(skip(self))]
    pub fn show(&self) {
        self.popover.popup();
    }

    /// Hide the popover
    #[tracing::instrument(skip(self))]
    pub fn hide(&self) {
        self.popover.popdown();
    }

    /// Get a reference to the underlying GtkPopover
    #[tracing::instrument(skip(self))]
    pub fn widget(&self) -> &gtk::Popover {
        &self.popover
    }

    /// Set the hover delay in milliseconds
    #[tracing::instrument(skip(self))]
    pub fn set_delay(&mut self, delay_ms: u32) {
        self.delay_ms = delay_ms;
    }
}

impl Drop for PopoverController {
    #[tracing::instrument(skip(self))]
    fn drop(&mut self) {
        // Cancel any pending timer
        if let Some(id) = self.timer_id.borrow_mut().take() {
            id.remove();
        }
    }
}
