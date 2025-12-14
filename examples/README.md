# Richmon File Watcher Examples

This directory contains examples demonstrating the file watching capability of richmon.

## Overview

The File data source type allows background processes to write status to a file, and richmon picks it up instantly using inotify. This is ideal for:

- Long-running daemons that update periodically
- Event-driven status updates
- Integration with external tools
- Low-latency status display (no polling delay)

## Examples

### 1. Test Script (`file-watcher-test.sh`)

Interactive test script that demonstrates various file watching features.

**Usage:**
```bash
./examples/file-watcher-test.sh
```

**What it tests:**
- Simple text updates
- Text with icons
- Multiple elements
- Tooltips
- Styled text (colors, bold)
- Rapid updates (debouncing)
- Live system stats
- File deletion and recreation
- Context menus

### 2. Bitcoin Price Daemon (`bitcoin-price-daemon.sh`)

Real-world example: a background daemon that fetches Bitcoin price every 30 seconds.

**Features:**
- Fetches price from CoinGecko API
- Color-coded price changes (green=up, red=down, yellow=same)
- Direction indicators (↗↘→)
- Tooltip with detailed info
- Click to open CoinGecko
- Context menu with refresh and links

**Usage:**
```bash
# Start the daemon in background
./examples/bitcoin-price-daemon.sh &

# Configure richmon to watch /tmp/richmon-btc
# (Use file-watcher-config.json as a starting point)
```

**Config for richmon:**
```json
{
  "items": [
    {
      "id": "btc",
      "source": {
        "type": "file",
        "path": "/tmp/richmon-btc",
        "debounce_ms": 100
      }
    }
  ]
}
```

**Stop the daemon:**
```bash
pkill -f bitcoin-price-daemon
```

### 3. Sample Config (`file-watcher-config.json`)

Example configuration file with multiple file-watched items.

**Usage:**
```bash
# Copy to richmon config location
cp examples/file-watcher-config.json ~/.config/xfce4/panel/richmon-X.json

# Or use as reference to modify existing config
```

## How It Works

### Architecture

```
External Process → Writes to file → inotify → richmon → Panel Update
```

1. **External Process**: Your script/daemon writes XML to a file
2. **File System**: File is modified
3. **inotify**: Kernel notifies richmon of change (instant)
4. **Debouncing**: richmon waits for `debounce_ms` of quiet time
5. **Read & Parse**: richmon reads file and parses XML
6. **Panel Update**: UI updates with new content

### XML Format

The file should contain richmon XML format:

```xml
<txt>Text to display</txt>
<tool>Tooltip text</tool>
<click>command to run on click</click>
<menu>
  <item label="Menu Item" exec="command" />
  <separator />
  <item label="Another Item" exec="command" />
</menu>
```

See main README for full XML format specification.

### Debouncing

The `debounce_ms` setting prevents excessive updates during rapid file changes.

**Example:**
- `debounce_ms: 100` (default)
- Script writes to file 10 times in 50ms
- richmon waits 100ms after last write
- Only reads file once
- Result: 1 panel update instead of 10

**Guidelines:**
- High-frequency updates (>1/sec): use 50-100ms
- Medium frequency (1/sec): use 100-200ms
- Low frequency (<1/sec): use 200-500ms

### File Doesn't Exist Yet?

No problem! richmon watches the parent directory and detects when the file is created.

**Example:**
```bash
# richmon is configured to watch /tmp/status
# File doesn't exist yet - richmon watches /tmp

# Later, your script creates it:
echo "<txt>Hello</txt>" > /tmp/status

# richmon instantly detects creation and reads it
```

## Writing Your Own Daemon

### Basic Template

```bash
#!/bin/bash

OUTPUT_FILE="/tmp/richmon-myapp"
UPDATE_INTERVAL=5  # seconds

while true; do
    # Generate your status here
    STATUS="$(get_status)"

    # Write to file (richmon picks this up instantly)
    echo "<txt>$STATUS</txt>" > "$OUTPUT_FILE"

    # Wait for next update
    sleep "$UPDATE_INTERVAL"
done
```

### Advanced Template with Error Handling

```bash
#!/bin/bash

OUTPUT_FILE="/tmp/richmon-myapp"
UPDATE_INTERVAL=5

# Cleanup on exit
cleanup() {
    rm -f "$OUTPUT_FILE"
    exit 0
}
trap cleanup SIGINT SIGTERM

# Function to write status
write_status() {
    local status="$1"
    local color="${2:-#ffffff}"

    cat > "$OUTPUT_FILE" <<EOF
<txt><span color='$color'>$status</span></txt>
<tool>Last update: $(date '+%H:%M:%S')</tool>
EOF
}

while true; do
    # Try to get status
    if STATUS=$(get_status 2>&1); then
        write_status "$STATUS" "#00ff00"
    else
        write_status "Error: $STATUS" "#ff0000"
    fi

    sleep "$UPDATE_INTERVAL"
done
```

### Python Example

```python
#!/usr/bin/env python3
import time
import sys

OUTPUT_FILE = '/tmp/richmon-myapp'
UPDATE_INTERVAL = 5

def get_status():
    # Your status logic here
    return "Status OK"

def write_status(text, color='#ffffff'):
    xml = f"""<txt><span color='{color}'>{text}</span></txt>
<tool>Last update: {time.strftime('%H:%M:%S')}</tool>"""

    with open(OUTPUT_FILE, 'w') as f:
        f.write(xml)

def main():
    try:
        while True:
            try:
                status = get_status()
                write_status(status, '#00ff00')
            except Exception as e:
                write_status(f'Error: {e}', '#ff0000')

            time.sleep(UPDATE_INTERVAL)
    except KeyboardInterrupt:
        # Cleanup
        import os
        os.unlink(OUTPUT_FILE)
        sys.exit(0)

if __name__ == '__main__':
    main()
```

## Integration Examples

### Monitor Long-Running Build

```bash
#!/bin/bash
# build-monitor.sh - Write build status to file

OUTPUT="/tmp/richmon-build"

# Initial state
echo "<txt>⏳ Building...</txt><tool>Build started</tool>" > "$OUTPUT"

# Run build
if make all 2>&1 | tee build.log; then
    echo "<txt>✓ Build OK</txt><tool>Build succeeded</tool>" > "$OUTPUT"
else
    echo "<txt>✗ Build Failed</txt><tool>Build failed - check build.log</tool>" > "$OUTPUT"
fi
```

### Monitor Service Status

```bash
#!/bin/bash
# service-monitor.sh - Monitor systemd service

SERVICE="nginx"
OUTPUT="/tmp/richmon-${SERVICE}"

while true; do
    if systemctl is-active --quiet "$SERVICE"; then
        echo "<txt>🟢 $SERVICE</txt><tool>Service is running</tool>" > "$OUTPUT"
    else
        echo "<txt>🔴 $SERVICE</txt><tool>Service is stopped</tool>" > "$OUTPUT"
    fi
    sleep 5
done
```

### Monitor File Changes

```bash
#!/bin/bash
# file-change-monitor.sh - Show last modified time of a file

WATCHED_FILE="/path/to/important/file"
OUTPUT="/tmp/richmon-filewatch"

while true; do
    if [ -f "$WATCHED_FILE" ]; then
        MTIME=$(stat -c %y "$WATCHED_FILE" | cut -d. -f1)
        echo "<txt>📝 Updated: $MTIME</txt>" > "$OUTPUT"
    else
        echo "<txt>❌ File missing</txt>" > "$OUTPUT"
    fi
    sleep 10
done
```

## Comparison with Command Source

| Feature | File Watching | Command Polling |
|---------|---------------|-----------------|
| **Latency** | Instant (+ debounce) | Up to interval_ms |
| **CPU Usage** | Idle until change | Spawns process periodically |
| **Best For** | Event-driven updates | Active monitoring (CPU, memory) |
| **External Process** | Long-running daemon | No daemon needed |
| **Update Trigger** | File write | Timer |
| **Examples** | Build status, notifications | System stats, uptime |

## Tips

1. **Use atomic writes**: Write to temp file, then `mv` to target
   ```bash
   echo "<txt>New content</txt>" > /tmp/status.tmp
   mv /tmp/status.tmp /tmp/status
   ```

2. **Add timestamps**: Include update time in tooltip
   ```bash
   echo "<txt>Status</txt><tool>Updated: $(date)</tool>" > file
   ```

3. **Handle errors gracefully**: Show error state instead of crashing
   ```bash
   if ! fetch_data; then
       echo "<txt><span color='red'>Error</span></txt>" > file
   fi
   ```

4. **Use systemd for daemons**: Create a user service
   ```ini
   [Unit]
   Description=Richmon Bitcoin Price Daemon

   [Service]
   ExecStart=/path/to/bitcoin-price-daemon.sh
   Restart=always

   [Install]
   WantedBy=default.target
   ```

5. **Log to file**: Keep a log separate from the status file
   ```bash
   echo "Status update" >> /var/log/myapp.log
   echo "<txt>Status</txt>" > /tmp/richmon-myapp
   ```

## Troubleshooting

### Panel doesn't update

1. Check file path in config is correct
2. Verify file is actually being written: `watch -n1 cat /tmp/richmon-file`
3. Check richmon logs: `journalctl -f | grep richmon`
4. Verify debounce isn't too high

### Updates are slow

- Reduce `debounce_ms` in config (try 50ms)
- Check if external process is actually writing frequently

### File doesn't exist error

- richmon will watch parent directory until file is created
- Verify parent directory exists and is writable
- Check permissions

### High CPU usage

- Increase `debounce_ms` if file is updated too frequently
- Check for infinite write loop in external process
- Use atomic writes to prevent partial reads

## Further Reading

- See `docs/file-watcher-implementation.md` for technical details
- See main README for richmon XML format specification
- See `src/exec/file_watcher.rs` for implementation
