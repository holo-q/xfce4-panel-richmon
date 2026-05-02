//! XML parser for command output
//!
//! Parses genmon-compatible tags plus richmon extensions.
//! Falls back to plain text if no XML tags detected.
//!
//! IMPORTANT: <txt> and <tool> tags preserve inner content including pango markup
//! like <span font='FontAwesome'>...</span>. This is extracted via regex before
//! XML parsing to avoid the XML parser consuming pango tags.

use quick_xml::events::Event;
use quick_xml::Reader;

use super::elements::*;

pub struct Parser;

impl Parser {
    /// Extract raw inner content for tags that support pango markup.
    /// Returns the content and the input with those tags replaced by placeholders.
    #[tracing::instrument(skip(output))]
    fn extract_pango_content(output: &str) -> (Option<String>, Option<String>, String) {
        let mut txt_content = None;
        let mut tool_content = None;
        let mut processed = output.to_string();

        // Extract <txt>...</txt> content (preserving pango markup)
        if let Some(start) = processed.find("<txt>") {
            if let Some(end) = processed.find("</txt>") {
                let inner_start = start + 5; // len("<txt>")
                if inner_start < end {
                    txt_content = Some(processed[inner_start..end].to_string());
                    // Replace with placeholder that won't interfere with XML parsing
                    processed = format!(
                        "{}<txt>__TXT_PLACEHOLDER__</txt>{}",
                        &processed[..start],
                        &processed[end + 6..]
                    );
                }
            }
        }

        // Extract <tool>...</tool> content (preserving pango markup)
        if let Some(start) = processed.find("<tool>") {
            if let Some(end) = processed.find("</tool>") {
                let inner_start = start + 6; // len("<tool>")
                if inner_start < end {
                    tool_content = Some(processed[inner_start..end].to_string());
                    processed = format!(
                        "{}<tool>__TOOL_PLACEHOLDER__</tool>{}",
                        &processed[..start],
                        &processed[end + 7..]
                    );
                }
            }
        }

        (txt_content, tool_content, processed)
    }

    /// Parse command output into structured elements
    #[tracing::instrument(skip(output))]
    pub fn parse(output: &str) -> ParsedOutput {
        let output = output.trim();

        // Check if output contains XML tags
        if !output.contains('<') {
            // Plain text fallback (genmon compatibility)
            return ParsedOutput {
                text: Some(output.to_string()),
                ..Default::default()
            };
        }

        // Pre-extract txt and tool content to preserve pango markup
        let (txt_content, tool_content, processed) = Self::extract_pango_content(output);
        tracing::debug!("Extracted: txt={:?}", txt_content);

        // Wrap in root element for parsing
        let wrapped = format!("<root>{}</root>", processed);
        let mut reader = Reader::from_str(&wrapped);
        reader.trim_text(true);

        let mut result = ParsedOutput::default();
        let mut _current_tag: Option<String> = None;
        let mut text_buf = String::new();

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    _current_tag = Some(tag.clone());
                    text_buf.clear();

                    // Handle tags with attributes
                    match tag.as_str() {
                        "stream" => {
                            if let Some(stream) = Self::parse_stream_attrs(&e) {
                                result.streams.push(stream);
                            }
                        }
                        "popover" => {
                            result.popover = Self::parse_popover(&mut reader, &e);
                        }
                        "menu" => {
                            result.menu = Self::parse_menu(&mut reader, &e);
                        }
                        _ => {}
                    }
                }
                Ok(Event::Text(e)) => {
                    if let Ok(text) = e.unescape() {
                        text_buf.push_str(&text);
                    }
                }
                Ok(Event::End(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();

                    match tag.as_str() {
                        // Use pre-extracted content for txt/tool to preserve pango markup
                        "txt" => {
                            result.text = txt_content.clone().or_else(|| Some(text_buf.clone()))
                        }
                        "tool" => {
                            result.tooltip = tool_content.clone().or_else(|| Some(text_buf.clone()))
                        }
                        "img" => result.image = Some(text_buf.clone()),
                        "icon" => result.icon = Some(text_buf.clone()),
                        "bar" => {
                            if let Ok(val) = text_buf.parse::<u8>() {
                                result.bar = Some(val.min(100));
                            }
                        }
                        "css" => result.css = Some(text_buf.clone()),
                        "click" => result.click_cmd = Some(text_buf.clone()),
                        "txtclick" => result.txtclick_cmd = Some(text_buf.clone()),
                        "iconclick" => result.iconclick_cmd = Some(text_buf.clone()),
                        _ => {}
                    }

                    _current_tag = None;
                    text_buf.clear();
                }
                Ok(Event::Empty(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    if tag == "stream" {
                        if let Some(stream) = Self::parse_stream_attrs(&e) {
                            result.streams.push(stream);
                        }
                    }
                }
                Ok(Event::Eof) => break,
                Err(e) => {
                    eprintln!("richmon: XML parse error: {}", e);
                    break;
                }
                _ => {}
            }
        }

        result
    }

    /// Parse stream tag attributes
    #[tracing::instrument(skip(e))]
    fn parse_stream_attrs(e: &quick_xml::events::BytesStart) -> Option<StreamDef> {
        let mut stream_type = String::new();
        let mut path = String::new();
        let mut debounce = 100u32;
        let mut bus = String::from("session");
        let mut interface = String::new();
        let mut signal = String::new();

        for attr in e.attributes().flatten() {
            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
            let val = String::from_utf8_lossy(&attr.value).to_string();

            match key.as_str() {
                "type" => stream_type = val,
                "path" => path = val,
                "debounce" => debounce = val.parse().unwrap_or(100),
                "bus" => bus = val,
                "interface" => interface = val,
                "signal" => signal = val,
                _ => {}
            }
        }

        match stream_type.as_str() {
            "file" => Some(StreamDef::File {
                path,
                debounce_ms: debounce,
            }),
            "dbus" => Some(StreamDef::Dbus {
                bus,
                path,
                interface,
                signal,
            }),
            "socket" => Some(StreamDef::Socket { path }),
            "fifo" => Some(StreamDef::Fifo { path }),
            _ => None,
        }
    }

    /// Parse popover tag and its content
    #[tracing::instrument(skip(reader, start))]
    fn parse_popover(
        reader: &mut Reader<&[u8]>,
        start: &quick_xml::events::BytesStart,
    ) -> Option<PopoverDef> {
        let mut delay = 500u32;
        let mut width = None;
        let mut height = None;

        for attr in start.attributes().flatten() {
            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
            let val = String::from_utf8_lossy(&attr.value).to_string();

            match key.as_str() {
                "delay" => delay = val.parse().unwrap_or(500),
                "width" => width = val.parse().ok(),
                "height" => height = val.parse().ok(),
                _ => {}
            }
        }

        let mut content = Vec::new();
        let mut text_buf = String::new();
        let mut current_tag: Option<String> = None;

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    current_tag = Some(String::from_utf8_lossy(e.name().as_ref()).to_string());
                    text_buf.clear();
                }
                Ok(Event::Text(e)) => {
                    if let Ok(text) = e.unescape() {
                        text_buf.push_str(&text);
                    }
                }
                Ok(Event::End(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    if tag == "popover" {
                        break;
                    }

                    match tag.as_str() {
                        "txt" => content.push(PopoverElement::Text(text_buf.clone())),
                        "img" => content.push(PopoverElement::Image(text_buf.clone())),
                        "icon" => content.push(PopoverElement::Icon(text_buf.clone())),
                        "bar" => {
                            if let Ok(val) = text_buf.parse::<u8>() {
                                content.push(PopoverElement::Bar(val.min(100)));
                            }
                        }
                        _ => {}
                    }

                    current_tag = None;
                    text_buf.clear();
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
        }

        Some(PopoverDef {
            delay_ms: delay,
            width,
            height,
            content,
        })
    }

    /// Parse menu tag and its items
    ///
    /// Supports `trigger` attribute:
    /// - `<menu>` or `<menu trigger="right">`: right-click opens menu (default)
    /// - `<menu trigger="left">` or `<menu trigger="click">`: left-click opens menu
    #[tracing::instrument(skip(reader, start))]
    fn parse_menu(
        reader: &mut Reader<&[u8]>,
        start: &quick_xml::events::BytesStart,
    ) -> Option<MenuDef> {
        use super::elements::MenuTrigger;

        // Parse trigger attribute
        let mut trigger = MenuTrigger::Right;
        for attr in start.attributes().flatten() {
            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
            if key == "trigger" {
                let val = String::from_utf8_lossy(&attr.value).to_lowercase();
                trigger = match val.as_str() {
                    "left" | "click" => MenuTrigger::Left,
                    _ => MenuTrigger::Right,
                };
            }
        }

        let items = Self::parse_menu_items(reader, "menu");
        Some(MenuDef { items, trigger })
    }

    /// Parse menu items recursively
    #[tracing::instrument(skip(reader))]
    fn parse_menu_items(reader: &mut Reader<&[u8]>, end_tag: &str) -> Vec<MenuItem> {
        let mut items = Vec::new();

        loop {
            match reader.read_event() {
                Ok(Event::Start(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();

                    if tag == "item" {
                        let mut label = String::new();
                        let mut cmd = String::new();
                        let mut icon = None;
                        let mut confirm = None;

                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
                            let val = String::from_utf8_lossy(&attr.value).to_string();

                            match key.as_str() {
                                "label" => label = val,
                                "cmd" => cmd = val,
                                "icon" => icon = Some(val),
                                "confirm" => confirm = Some(val),
                                _ => {}
                            }
                        }

                        items.push(MenuItem::Action {
                            label,
                            cmd,
                            icon,
                            confirm,
                        });
                    } else if tag == "submenu" {
                        let mut label = String::new();
                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
                            if key == "label" {
                                label = String::from_utf8_lossy(&attr.value).to_string();
                            }
                        }
                        let sub_items = Self::parse_menu_items(reader, "submenu");
                        items.push(MenuItem::Submenu {
                            label,
                            items: sub_items,
                        });
                    }
                }
                Ok(Event::Empty(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();

                    if tag == "separator" {
                        items.push(MenuItem::Separator);
                    } else if tag == "item" {
                        let mut label = String::new();
                        let mut cmd = String::new();
                        let mut icon = None;
                        let mut confirm = None;

                        for attr in e.attributes().flatten() {
                            let key = String::from_utf8_lossy(attr.key.as_ref()).to_string();
                            let val = String::from_utf8_lossy(&attr.value).to_string();

                            match key.as_str() {
                                "label" => label = val,
                                "cmd" => cmd = val,
                                "icon" => icon = Some(val),
                                "confirm" => confirm = Some(val),
                                _ => {}
                            }
                        }

                        items.push(MenuItem::Action {
                            label,
                            cmd,
                            icon,
                            confirm,
                        });
                    }
                }
                Ok(Event::End(e)) => {
                    let tag = String::from_utf8_lossy(e.name().as_ref()).to_string();
                    if tag == end_tag {
                        break;
                    }
                }
                Ok(Event::Eof) => break,
                Err(_) => break,
                _ => {}
            }
        }

        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[tracing::instrument]
    fn test_plain_text() {
        let output = Parser::parse("Hello World");
        assert_eq!(output.text, Some("Hello World".to_string()));
    }

    #[test]
    #[tracing::instrument]
    fn test_genmon_tags() {
        let output = Parser::parse("<txt>CPU: 45%</txt><bar>45</bar><tool>Tooltip</tool>");
        assert_eq!(output.text, Some("CPU: 45%".to_string()));
        assert_eq!(output.bar, Some(45));
        assert_eq!(output.tooltip, Some("Tooltip".to_string()));
    }

    #[test]
    #[tracing::instrument]
    fn test_bar_clamping() {
        let output = Parser::parse("<bar>150</bar>");
        assert_eq!(output.bar, Some(100));
    }
}
