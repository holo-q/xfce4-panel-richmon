# Richmon Configuration Guide

## Overview

Richmon uses JSON configuration files located in `~/.config/xfce4/panel/`.
The config file name is based on the plugin ID: `richmon-<plugin-id>.json`

## Finding Your Plugin ID

```bash
xfconf-query -c xfce4-panel -lv | grep richmon
# Output: /plugins/plugin-21    richmon
# Your config file: ~/.config/xfce4/panel/richmon-21.json
```

## Config Structure

```json
{
  "items": [
    {
      "id": "unique-item-id",
      "source": {
        "type": "command",
        "command": "your-command-here",
        "interval_ms": 1000
      },
      "format": null
    }
  ],
  "use_label": false,
  "label": "",
  "font": null,
  "single_row": true
}
```

## Data Sources

### Command Source

Executes a command at regular intervals:

```json
{
  "type": "command",
  "command": "date '+<txt>%H:%M:%S</txt>'",
  "interval_ms": 1000
}
```

### File Source

Watches a file for changes (uses inotify):

```json
{
  "type": "file",
  "path": "/tmp/my-status.txt",
  "debounce_ms": 100
}
```

### Socket Source

Reads from a Unix socket:

```json
{
  "type": "socket",
  "path": "/tmp/my-socket.sock"
}
```

### FIFO Source

Reads from a named pipe:

```json
{
  "type": "fifo",
  "path": "/tmp/my-pipe"
}
```

### D-Bus Source

Subscribes to D-Bus signals:

```json
{
  "type": "dbus",
  "bus": "session",
  "path": "/org/example/Object",
  "interface": "org.example.Interface",
  "signal": "SignalName"
}
```

## Output Format (Genmon-Compatible)

Commands should output XML-like tags:

```bash
echo '<txt>Display Text</txt><tool>Tooltip Text</tool>'
```

### Supported Tags

- `<txt>` - Main display text
- `<tool>` - Tooltip text
- `<img>` - Image path
- `<icon>` - Icon name (from theme)
- `<bar>` - Progress bar (0-100)
- `<css>` - Custom CSS styling
- `<click>` - Command to run on click
- `<txtclick>` - Command to run when clicking text
- `<iconclick>` - Command to run when clicking icon

### Plain Text Fallback

If no XML tags are detected, output is treated as plain text:

```bash
echo "CPU: 45%"
```

## Example Configs

### Simple Clock

```json
{
  "items": [
    {
      "id": "clock",
      "source": {
        "type": "command",
        "command": "date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>'",
        "interval_ms": 1000
      }
    }
  ],
  "use_label": false,
  "label": "",
  "font": null,
  "single_row": true
}
```

### CPU Monitor

```bash
#!/bin/bash
usage=$(top -bn1 | grep "Cpu(s)" | awk '{print $2}' | cut -d'%' -f1)
echo "<txt>CPU: ${usage}%</txt><bar>${usage}</bar><tool>CPU Usage</tool>"
```

```json
{
  "items": [
    {
      "id": "cpu",
      "source": {
        "type": "command",
        "command": "/path/to/cpu-monitor.sh",
        "interval_ms": 2000
      }
    }
  ],
  "use_label": false,
  "label": "",
  "font": null,
  "single_row": true
}
```

### Multiple Items

```json
{
  "items": [
    {
      "id": "cpu",
      "source": {
        "type": "command",
        "command": "echo '<txt>CPU: 45%</txt>'",
        "interval_ms": 2000
      }
    },
    {
      "id": "mem",
      "source": {
        "type": "command",
        "command": "echo '<txt>MEM: 8.2G</txt>'",
        "interval_ms": 5000
      }
    }
  ],
  "use_label": false,
  "label": "",
  "font": null,
  "single_row": true
}
```

## Testing Your Config

1. Create/edit your config file:
   ```bash
   nano ~/.config/xfce4/panel/richmon-<id>.json
   ```

2. Test your commands independently:
   ```bash
   date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>'
   ```

3. Restart the panel:
   ```bash
   xfce4-panel --restart
   ```

4. Check for errors:
   ```bash
   journalctl --user -u xfce4-panel.service -f
   ```

## Current Test Config

Location: `~/.config/xfce4/panel/richmon-21.json`

This config displays:
- "Hello Richmon!" (updates every 2 seconds)
- Current time in HH:MM:SS format (updates every 1 second)

Both items show tooltips when hovered.

## Troubleshooting

### Config not loading

- Verify plugin ID matches file name
- Check JSON syntax is valid
- Ensure file has proper permissions
- Restart panel after config changes

### Commands not executing

- Test command in terminal first
- Check command output format
- Verify interval_ms is set correctly
- Look for errors in panel logs

### Empty display

- Ensure command outputs valid XML tags
- Check that `<txt>` tag contains content
- Verify command exits successfully
