//! Main panel widget
//!
//! Renders parsed output as GTK widgets in the panel.

use gtk::prelude::*;
use pango::prelude::*;
use std::cell::RefCell;
use std::rc::Rc;

use crate::app::AppState;
use crate::exec::CommandRunner;
use crate::output::{MenuDef, MenuTrigger, ParsedOutput, PopoverDef, PopoverElement};
use crate::ui::{ContextMenu, PopoverController};

// =============================================================================
// Layout Constants
// =============================================================================

/// Default spacing between items (within groups) and between groups (in content_box)
/// Used for visual consistency - both use the same value by default
const DEFAULT_ITEM_SPACING: i32 = 6;

/// Extra margin applied after workspace boundaries in multi-indicator mode
/// This creates visual separation between sessions on different workspaces
const WORKSPACE_BOUNDARY_MARGIN: i32 = DEFAULT_ITEM_SPACING;

const DOT_RADIUS: f64 = 4.0;
const DOT_SPACING: f64 = 10.0;
const DOT_BASE_MARGIN: f64 = 4.0;
const HIGHLIGHT_BG_PAD_X: f64 = 4.0;

fn dot_layout_width(dots: &[crate::output::CairoDot]) -> i32 {
    if dots.is_empty() {
        return 0;
    }

    let workspace_gaps = dots
        .windows(2)
        .filter(|pair| match (pair[0].workspace, pair[1].workspace) {
            (Some(a), Some(b)) => a != b,
            (Some(_), None) | (None, Some(_)) => true,
            (None, None) => false,
        })
        .count() as f64;

    (dots.len() as f64 * DOT_SPACING
        + DOT_BASE_MARGIN * 2.0
        + workspace_gaps * WORKSPACE_BOUNDARY_MARGIN as f64
        + HIGHLIGHT_BG_PAD_X * 2.0)
        .ceil() as i32
}

fn draw_highlight_bg(ctx: &cairo::Context, color: &gdk::RGBA, start: f64, end: f64, height: f64) {
    ctx.rectangle(start, 0.0, end - start, height);
    ctx.set_source_rgba(
        color.red() as f64,
        color.green() as f64,
        color.blue() as f64,
        0.28,
    );
    let _ = ctx.fill();
}

// =============================================================================
// Font Size Constants
// =============================================================================

/// Panel padding subtracted from size before font calculation
/// Accounts for panel borders/margins that reduce available space
const FONT_PANEL_PADDING: i32 = 4;

/// Conversion factor from pixels to points (px * 0.75 ≈ pt at 96 DPI)
const FONT_PX_TO_PT: f64 = 0.75;

/// Minimum font size in points (floor for readability)
const FONT_MIN_PT: f64 = 6.0;

/// Strip pango XML tags from markup text, returning just the text content.
/// This is a simple parser that handles nested tags correctly.
/// Used to detect empty labels where markup contains only styling (e.g., `<span foreground="..."></span>`).
fn strip_pango_tags(markup: &str) -> String {
    let mut result = String::with_capacity(markup.len());
    let mut in_tag = false;

    for ch in markup.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => result.push(ch),
            _ => {}
        }
    }

    result
}

/// Measure a label's ink overhang (how much the ink extends beyond logical bounds).
/// Nerd Font icons often have ink_rect wider than logical_rect, causing clipping
/// when GTK layouts based on logical bounds. Returns overhang in pixels (0 if none).
fn measure_ink_overhang(label: &gtk::Label) -> i32 {
    let Some(layout) = label.layout() else {
        return 0;
    };

    let (ink_rect, logical_rect) = layout.extents();

    // Convert from Pango units to pixels
    let ink_width = ink_rect.width() / pango::SCALE;
    let logical_width = logical_rect.width() / pango::SCALE;

    // Overhang is how much ink extends beyond logical bounds
    // Also account for ink starting before logical origin (negative x offset)
    let ink_x = ink_rect.x() / pango::SCALE;
    let logical_x = logical_rect.x() / pango::SCALE;

    let left_overhang = (logical_x - ink_x).max(0);
    let right_overhang = ((ink_x + ink_width) - (logical_x + logical_width)).max(0);

    left_overhang + right_overhang
}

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
            // Must use set_no_show_all+hide to fully remove from layout
            // (set_visible alone still allocates space)
            label.set_no_show_all(true);
            label.hide();
        }

        // Spacing between groups matches default item spacing for visual consistency
        let content_box = gtk::Box::new(state.orientation, DEFAULT_ITEM_SPACING);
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
        progress_bar
            .style_context()
            .add_class("richmon_progressbar");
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
        // Calculate max font size from panel dimensions
        let max_pt = ((state.size - FONT_PANEL_PADDING) as f64 * FONT_PX_TO_PT).max(FONT_MIN_PT);

        let mut css = String::from(".richmon_value {\n");

        // Apply font from config, capping size to fit panel
        // Use monospace fallback after icon font for consistent number/text rendering
        if let Some(ref font) = state.config.font {
            let font_desc = pango::FontDescription::from_string(font);
            if let Some(fam) = font_desc.family() {
                // Font stack: configured font (icons) → monospace fallback for text
                css.push_str(&format!(
                    "    font-family: \"{}\", \"JetBrains Mono\", \"Fira Code\", monospace;\n",
                    fam
                ));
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

        // Button styling for left-trigger menus (richspace-style clickable buttons)
        // Applied when menu has trigger="left" - makes the widget look like a clickable button
        css.push_str(
            r#"
.richmon_button {
    padding: 2px 6px;
    margin: 1px 2px;
    border-radius: 4px;
    background: transparent;
    transition: all 60ms ease;
}

.richmon_button:hover {
    background: rgba(255, 255, 255, 0.1);
    transition: none;
}

.richmon_button:active {
    background: alpha(@theme_selected_bg_color, 0.3);
}
"#,
        );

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
        let process_item = |item_id: &str,
                            item_outputs: &std::collections::HashMap<String, ParsedOutput>,
                            combined_tooltip: &mut String,
                            click_cmd: &Rc<RefCell<Option<String>>>,
                            menu_def: &Rc<RefCell<Option<MenuDef>>>|
         -> Option<String> {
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
                *click_cmd.borrow_mut() = output
                    .txtclick_cmd
                    .clone()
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
            // Must use set_no_show_all+hide to fully remove from layout (set_visible alone still allocates space)
            self.value_label.set_no_show_all(true);
            self.value_label.hide();

            // Recreate group boxes if count changed
            if self.group_boxes.len() != state.config.groups.len() {
                for box_widget in self.group_boxes.drain(..) {
                    self.content_box.remove(&box_widget);
                }
                self.group_popovers.clear();

                // Create fresh box for each group
                for group in state.config.groups.iter() {
                    let item_spacing = group
                        .item_spacing
                        .map(|s| s as i32)
                        .unwrap_or(DEFAULT_ITEM_SPACING);
                    let group_box = gtk::Box::new(gtk::Orientation::Horizontal, item_spacing);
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

                // Track last label for ink overhang measurement at group boundary
                let mut last_label: Option<gtk::Label> = None;

                // Track previous label for ink overhang compensation WITHIN group
                // Nerd font icons often extend beyond logical bounds - the next label
                // needs margin_start to avoid visual overlap with the previous icon's ink
                let mut prev_label: Option<gtk::Label> = None;

                // Track workspace boundary for margin on next label
                // When true, next label gets extra margin_start instead of inserting spacer widget
                // Uses WORKSPACE_BOUNDARY_MARGIN constant defined at module level
                let mut pending_workspace_gap = false;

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
                        // Cairo dot mode owns the geometry for dot indicators.
                        // Do not switch between Pango labels and DrawingArea based on transient
                        // visual state like `highlight_bg`; that changes widget allocation and
                        // makes every neighboring monitor subtly shift on workspace switches.
                        let use_cairo = !output.cairo_dots.is_empty();

                        if use_cairo {
                            tracing::debug!(
                                member = %member_id,
                                dots_count = output.cairo_dots.len(),
                                "Cairo dot mode: rendering with DrawingArea"
                            );

                            // Create DrawingArea for all dots in this output
                            let dots = output.cairo_dots.clone();
                            let drawing_area = gtk::DrawingArea::new();

                            // Calculate size from dot count plus semantic workspace gaps/highlights.
                            // Providers only mark `highlight_bg`; richmon owns the actual shape,
                            // color, alpha, and padding.
                            let dot_radius = DOT_RADIUS;
                            let dot_spacing = DOT_SPACING;
                            let width = dot_layout_width(&dots);
                            let height = state.size.max(16);
                            drawing_area.set_size_request(width, height);

                            drawing_area.connect_draw(move |widget, ctx| {
                                let height = widget.allocated_height() as f64;
                                let center_y = height / 2.0;
                                let selected_bg = widget
                                    .style_context()
                                    .lookup_color("theme_selected_bg_color")
                                    .unwrap_or_else(|| gdk::RGBA::new(0.27, 0.39, 0.55, 1.0));

                                // Track previous workspace for spacing
                                let mut prev_workspace: Option<i32> = None;
                                let mut x = dot_spacing / 2.0 + DOT_BASE_MARGIN; // Start with margin
                                let mut positioned = Vec::with_capacity(dots.len());

                                for dot in &dots {
                                    // Add extra space at workspace boundaries
                                    if let Some(prev) = prev_workspace {
                                        if dot.workspace.map(|w| w != prev).unwrap_or(false) {
                                            x += WORKSPACE_BOUNDARY_MARGIN as f64;
                                        }
                                    }
                                    prev_workspace = dot.workspace.or(prev_workspace);
                                    positioned.push((x, dot));
                                    x += dot_spacing;
                                }

                                let mut highlight_start: Option<f64> = None;
                                let mut highlight_end: Option<f64> = None;
                                for (x, dot) in &positioned {
                                    if dot.highlight_bg {
                                        highlight_start
                                            .get_or_insert(*x - dot_radius - HIGHLIGHT_BG_PAD_X);
                                        highlight_end = Some(*x + dot_radius + HIGHLIGHT_BG_PAD_X);
                                    } else if let (Some(start), Some(end)) =
                                        (highlight_start.take(), highlight_end.take())
                                    {
                                        draw_highlight_bg(ctx, &selected_bg, start, end, height);
                                    }
                                }
                                if let (Some(start), Some(end)) = (highlight_start, highlight_end) {
                                    draw_highlight_bg(ctx, &selected_bg, start, end, height);
                                }

                                for (x, dot) in positioned {
                                    // Use shared rendering from babel
                                    let ring_color =
                                        dot.ring_color.as_deref().map(babel::Rgb::from_hex);
                                    if let Some(ring_color) = ring_color {
                                        if dot.ring_intensity > 0.01 {
                                            let ring_radius =
                                                dot_radius * (1.0 + dot.ring_intensity * 0.5);
                                            let ring_alpha = dot.ring_intensity * 0.4;
                                            ctx.set_source_rgba(
                                                ring_color.r,
                                                ring_color.g,
                                                ring_color.b,
                                                ring_alpha,
                                            );
                                            ctx.arc(
                                                x,
                                                center_y,
                                                ring_radius,
                                                0.0,
                                                std::f64::consts::TAU,
                                            );
                                            ctx.fill().ok();
                                        }
                                    }
                                    let style = babel::DotStyle {
                                        color: babel::Rgb::from_hex(&dot.color),
                                        ring_intensity: if ring_color.is_some() {
                                            0.0
                                        } else {
                                            dot.ring_intensity
                                        },
                                        scale: dot.scale,
                                        ..Default::default()
                                    };
                                    babel::render::render_dot(ctx, x, center_y, dot_radius, &style);
                                }

                                glib::Propagation::Proceed
                            });

                            group_box.pack_start(&drawing_area, false, false, 0);
                            drawing_area.show();
                        } else if !output.texts.is_empty() {
                            // Multi-indicator mode: each entry in texts becomes its own label
                            // This avoids ink_rect overlap issues with Nerd Font icons
                            // Empty strings mark workspace boundaries (add margin to next label)
                            tracing::debug!(
                                member = %member_id,
                                texts_count = output.texts.len(),
                                "Multi-indicator mode: rendering texts"
                            );
                            for text in &output.texts {
                                if text.is_empty() {
                                    // Workspace boundary marker - next label gets extra margin
                                    // Don't insert spacer widget (box spacing applies on both sides)
                                    pending_workspace_gap = true;
                                    continue;
                                }

                                let stripped = strip_pango_tags(text);
                                let trimmed = stripped.trim();
                                if trimmed.is_empty() {
                                    continue;
                                }

                                let label = gtk::Label::new(None);
                                label.style_context().add_class("richmon_value");
                                label.set_use_markup(true);
                                label.set_markup(text);

                                // Compute margin_start from previous label's ink overhang + workspace gap
                                // Nerd font icons often extend beyond logical bounds - this compensates
                                let mut margin_start = prev_label
                                    .as_ref()
                                    .map(|l| measure_ink_overhang(l))
                                    .unwrap_or(0);
                                if pending_workspace_gap {
                                    margin_start += WORKSPACE_BOUNDARY_MARGIN;
                                    pending_workspace_gap = false;
                                }
                                if margin_start > 0 {
                                    label.set_margin_start(margin_start);
                                }

                                group_box.pack_start(&label, false, false, 0);
                                label.show();
                                tracing::debug!(
                                    member = %member_id,
                                    text = %text,
                                    "Created multi-indicator label"
                                );
                                prev_label = Some(label.clone());
                                last_label = Some(label);
                            }
                        } else if let Some(ref text) = output.text {
                            // Single-indicator mode (legacy): one label from text field
                            // Skip empty/whitespace text - don't create labels that waste space
                            // Post sources wrap labels in <span foreground="...">content</span>
                            //
                            // IMPORTANT: pango::parse_markup and gtk::Label::text() both have
                            // bugs/issues where they return garbage bytes for empty spans.
                            // Strip XML tags manually to check actual text content.
                            let stripped = strip_pango_tags(text);
                            let trimmed = stripped.trim();
                            tracing::debug!(
                                member = %member_id,
                                input_bytes = ?text.as_bytes(),
                                stripped_bytes = ?stripped.as_bytes(),
                                trimmed_len = trimmed.len(),
                                "strip markup"
                            );
                            if trimmed.is_empty() {
                                tracing::warn!(member = %member_id, raw = %text, "Skipping empty label - markup has no text");
                                continue;
                            }
                            tracing::debug!(
                                member = %member_id,
                                raw = %text,
                                trimmed_len = trimmed.len(),
                                "Creating label with text"
                            );
                            let label = gtk::Label::new(None);
                            label.style_context().add_class("richmon_value");
                            label.set_use_markup(true);
                            label.set_markup(text);

                            // Compute margin_start from previous label's ink overhang
                            // Nerd font icons often extend beyond logical bounds - this compensates
                            let margin_start = prev_label
                                .as_ref()
                                .map(|l| measure_ink_overhang(l))
                                .unwrap_or(0);
                            if margin_start > 0 {
                                label.set_margin_start(margin_start);
                            }

                            // Check if this item has a menu or click command
                            let item_menu = output.menu.clone();
                            let item_click = output
                                .txtclick_cmd
                                .clone()
                                .or_else(|| output.click_cmd.clone())
                                .or_else(|| output.iconclick_cmd.clone());

                            // For items with left-trigger menus, use actual gtk::Button
                            // This provides proper button styling and click behavior
                            let is_left_trigger = item_menu
                                .as_ref()
                                .map(|m| m.trigger == MenuTrigger::Left)
                                .unwrap_or(false);

                            if is_left_trigger {
                                // Create actual button widget (like richspace workspace buttons)
                                let button = gtk::Button::new();
                                button.set_relief(gtk::ReliefStyle::None);
                                button.style_context().add_class("richmon_button");
                                button.add(&label);

                                // Left-click opens menu
                                let menu_for_click = item_menu.clone();
                                button.connect_clicked(move |btn| {
                                    if let Some(ref menu) = menu_for_click {
                                        let gtk_menu = ContextMenu::build(menu, btn.upcast_ref());
                                        gtk_menu.popup_at_widget(
                                            btn,
                                            gdk::Gravity::SouthWest,
                                            gdk::Gravity::NorthWest,
                                            None,
                                        );
                                    }
                                });

                                // Right-click runs command (if any)
                                if let Some(cmd) = item_click.clone() {
                                    button.connect_button_press_event(move |_, event| {
                                        if event.button() == 3 {
                                            CommandRunner::spawn_click(&cmd);
                                            return glib::Propagation::Stop;
                                        }
                                        glib::Propagation::Proceed
                                    });
                                }

                                group_box.pack_start(&button, false, false, 0);
                                button.show_all();
                                tracing::debug!(
                                    member = %member_id,
                                    "Created button widget with left-trigger menu"
                                );
                            } else if item_menu.is_some() || item_click.is_some() {
                                // Right-trigger menu or click-only: use EventBox wrapper
                                let item_event_box = gtk::EventBox::new();
                                item_event_box.add(&label);

                                let menu_for_handler = item_menu.clone();
                                let click_for_handler = item_click.clone();
                                item_event_box.connect_button_press_event(move |widget, event| {
                                    match event.button() {
                                        1 => {
                                            // Left click runs command
                                            if let Some(ref cmd) = click_for_handler {
                                                CommandRunner::spawn_click(cmd);
                                            }
                                        }
                                        3 => {
                                            // Right click shows menu
                                            if let Some(ref menu) = menu_for_handler {
                                                let gtk_menu =
                                                    ContextMenu::build(menu, widget.upcast_ref());
                                                ContextMenu::popup(&gtk_menu, event);
                                            }
                                        }
                                        _ => {}
                                    }
                                    glib::Propagation::Stop
                                });

                                group_box.pack_start(&item_event_box, false, false, 0);
                                item_event_box.show_all();
                            } else {
                                // No menu/click - pack label directly
                                group_box.pack_start(&label, false, false, 0);
                                label.show();
                            }
                            prev_label = Some(label.clone());
                            last_label = Some(label);
                        }
                    }
                }

                // Measure ink overhang of last label - nerd font icons often extend
                // beyond their logical bounds, causing visual overlap at group boundaries
                let ink_overhang = last_label
                    .as_ref()
                    .map(|l| measure_ink_overhang(l))
                    .unwrap_or(0);

                // Add ink_overhang to margin_end to prevent visual overlap at group boundaries
                // Nerd font icons often render beyond their logical bounds - this compensates
                // Also add any explicit group.spacing for extra visual separation
                let margin_end = ink_overhang + group.spacing as i32;
                if margin_end > 0 {
                    group_box.set_margin_end(margin_end);
                }

                tracing::debug!(
                    group_idx,
                    ink_overhang,
                    group_spacing = group.spacing,
                    margin_end,
                    "Group rendered with ink overhang compensation"
                );

                // Force layout recalculation after dynamic label changes
                // Without this, the container may not resize to fit new content
                group_box.queue_resize();
            }

            // Also resize the content box to propagate layout changes up
            self.content_box.queue_resize();

            tracing::info!(
                "Rendered {} groups with per-group box containers",
                state.config.groups.len()
            );
        } else {
            // No groups defined - render all items in config order (legacy behavior)
            // Hide group boxes, use single value_label
            for group_box in &self.group_boxes {
                group_box.set_no_show_all(true);
                group_box.hide();
            }
            // Re-enable value_label (may have been hidden with set_no_show_all)
            self.value_label.set_no_show_all(false);
            self.value_label.show();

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
                        self.image
                            .set_from_icon_name(Some(icon), gtk::IconSize::Button);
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
                            self.content_box
                                .pack_end(&self.progress_bar, false, false, 0);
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

        // Add button styling for left-trigger menus (richspace-style clickable buttons)
        let ctx = self.event_box.style_context();
        if let Some(ref menu) = *self.menu_def.borrow() {
            if menu.trigger == MenuTrigger::Left {
                ctx.add_class("richmon_button");
            } else {
                ctx.remove_class("richmon_button");
            }
        } else {
            ctx.remove_class("richmon_button");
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
            self.image
                .set_from_icon_name(Some(icon), gtk::IconSize::Button);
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
                self.content_box
                    .pack_end(&self.progress_bar, false, false, 0);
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
        *self.click_cmd.borrow_mut() = output
            .txtclick_cmd
            .clone()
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
    /// Handles click events based on menu trigger configuration:
    /// - trigger="right" (default): left-click runs command, right-click shows menu
    /// - trigger="left": left-click shows menu, right-click runs command
    ///
    /// Uses Rc<RefCell<>> for interior mutability since GTK callbacks can't capture mut refs.
    #[tracing::instrument(skip_all)]
    fn setup_click_handler(
        &self,
        click_cmd: Rc<RefCell<Option<String>>>,
        menu_def: Rc<RefCell<Option<MenuDef>>>,
    ) {
        use crate::output::MenuTrigger;

        self.event_box
            .connect_button_press_event(move |widget, event| {
                let menu_opt = menu_def.borrow();
                let menu_trigger = menu_opt
                    .as_ref()
                    .map(|m| m.trigger.clone())
                    .unwrap_or(MenuTrigger::Right);

                match event.button() {
                    1 => {
                        // Left click
                        if menu_trigger == MenuTrigger::Left {
                            // Left-trigger menu: show menu on left click
                            if let Some(ref menu) = *menu_opt {
                                let gtk_menu = ContextMenu::build(menu, widget.upcast_ref());
                                ContextMenu::popup(&gtk_menu, event);
                            }
                        } else {
                            // Right-trigger menu: run command on left click
                            if let Some(ref cmd) = *click_cmd.borrow() {
                                CommandRunner::spawn_click(cmd);
                            }
                        }
                    }
                    3 => {
                        // Right click
                        if menu_trigger == MenuTrigger::Left {
                            // Left-trigger menu: run command on right click (if any)
                            if let Some(ref cmd) = *click_cmd.borrow() {
                                CommandRunner::spawn_click(cmd);
                            }
                        } else {
                            // Right-trigger menu: show menu on right click
                            if let Some(ref menu) = *menu_opt {
                                let gtk_menu = ContextMenu::build(menu, widget.upcast_ref());
                                ContextMenu::popup(&gtk_menu, event);
                            }
                        }
                    }
                    _ => {}
                }
                glib::Propagation::Proceed
            });
    }
}
