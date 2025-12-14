# File Watcher Implementation

## Overview

Implemented inotify-based file watching for the `File` data source type in richmon. This allows background processes to write status to a file, and richmon picks it up instantly using Linux's inotify subsystem.

## Architecture

### Components

1. **FileWatcherManager** (`src/exec/file_watcher.rs`)
   - Manages inotify watches for multiple files
   - Each file can have a different debounce interval
   - Handles files that don't exist yet (watches parent directory)
   - Sends updates to GTK main loop via glib::Sender

2. **FileChangeEvent**
   - Event structure containing file path, contents, and item_id
   - Used to route file changes to the correct monitor item

3. **App Integration** (`src/app.rs`)
   - New `FileChanged` event in AppEvent enum
   - FileWatcherManager instance in App struct
   - Automatic setup in `start_timers()` when File sources are present

### Data Flow

```
File System (inotify)
    ↓
notify crate (background thread)
    ↓
FileWatcherManager::event_loop
    ↓ (debounce + read file)
glib::Sender<FileChangeEvent>
    ↓
GTK Main Loop
    ↓
AppEvent::FileChanged
    ↓
Parser::parse()
    ↓
UI Update
```

### Key Features

1. **Debouncing**: Prevents excessive file reads during rapid changes
   - Configurable per-file via `debounce_ms` in config
   - Default: 100ms (from `default_debounce()`)

2. **Non-existent Files**: Watches parent directory until file is created
   - Useful for files that are recreated on each update
   - Example: `/tmp/status` might be deleted/recreated by external process

3. **Thread Safety**: Uses Arc<Mutex<>> for shared state
   - Background thread processes inotify events
   - Main thread only sees FileChangeEvent via glib channel

4. **Error Handling**: Gracefully handles file read errors
   - Logs to stderr but doesn't crash
   - Continues watching even if read fails

## Configuration

Example richmon config with File source:

```json
{
  "items": [
    {
      "id": "status",
      "source": {
        "type": "file",
        "path": "/tmp/richmon-status",
        "debounce_ms": 100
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

## Usage Example

### Background Process Writing Status

```bash
#!/bin/bash
# status-updater.sh - writes status to file every second

while true; do
    echo "<txt>$(date +%H:%M:%S)</txt>" > /tmp/richmon-status
    sleep 1
done
```

### Richmon Config

```json
{
  "items": [
    {
      "id": "time",
      "source": {
        "type": "file",
        "path": "/tmp/richmon-status",
        "debounce_ms": 50
      }
    }
  ]
}
```

## Implementation Details

### FileWatcherManager::new()

- Creates inotify watcher using notify crate's RecommendedWatcher
- Spawns background thread for event processing
- Sets up glib channel for sending updates to GTK

### FileWatcherManager::watch()

```rust
pub fn watch(&self, path: PathBuf, item_id: String, debounce_ms: u32) -> anyhow::Result<()>
```

- Adds a file to the watch list
- If file exists: watches the file directly
- If file doesn't exist: watches parent directory (waits for creation)
- Stores metadata: (item_id, debounce_ms) for routing and debouncing

### Event Loop (Background Thread)

1. Receives notify::Event from inotify
2. Filters for Modify/Create events only
3. Checks if path is in watch list
4. Applies debouncing (min time between notifications)
5. Reads file contents
6. Sends FileChangeEvent to main thread

### App::start_timers()

- Checks if any items have File sources
- Creates FileWatcherManager if needed
- Sets up channel bridge: FileChangeEvent → AppEvent::FileChanged
- Registers all File sources with watcher
- Triggers initial read for each File source

### App::handle_event()

New case for `AppEvent::FileChanged`:
```rust
AppEvent::FileChanged(file_event) => {
    // File watcher detected a change - parse and update
    let parsed = Parser::parse(&file_event.contents);
    self.state.borrow_mut().item_outputs.insert(file_event.item_id.clone(), parsed);
    self.state.borrow_mut().item_errors.remove(&file_event.item_id);
    self.widget.render_all(&self.state.borrow());
}
```

## Testing

### Manual Test

1. Create a test config:
```bash
cat > ~/.config/xfce4/panel/richmon-test.json <<EOF
{
  "items": [
    {
      "id": "test",
      "source": {
        "type": "file",
        "path": "/tmp/richmon-test",
        "debounce_ms": 100
      }
    }
  ],
  "use_label": false,
  "single_row": true
}
EOF
```

2. Start richmon with this config

3. Update the file from command line:
```bash
# Initial write
echo "<txt>Hello</txt>" > /tmp/richmon-test

# Update after a moment
echo "<txt>World</txt>" > /tmp/richmon-test

# Rapid updates (should be debounced)
for i in {1..10}; do
    echo "<txt>Update $i</txt>" > /tmp/richmon-test
done
```

4. Observe panel updates instantly (within debounce_ms)

### Debounce Test

```bash
# This script writes 10 times in rapid succession
# Only the last write should trigger a panel update (after 100ms quiet period)
for i in {1..10}; do
    echo "<txt>Burst $i</txt>" > /tmp/richmon-test
    sleep 0.01  # 10ms between writes
done
```

## Performance Considerations

1. **Memory**: One inotify watch descriptor per monitored file
   - Linux default: 8192 watches per user (can be increased)
   - Richmon typically monitors 1-10 files

2. **CPU**: Minimal overhead
   - inotify is kernel-level, extremely efficient
   - Background thread only wakes on actual file events
   - Debouncing prevents excessive parsing

3. **I/O**: File reads happen only on changes
   - No polling, no wasted reads
   - Debouncing coalesces rapid updates

## Future Enhancements

1. **Watch Recycling**: If a file is deleted and recreated, automatically update watch
2. **File Size Limits**: Reject files larger than X bytes
3. **Incremental Reading**: For large files, only read new content (tail -f style)
4. **Multi-file Aggregation**: One item watches multiple files
5. **Glob Patterns**: Watch all files matching a pattern

## Differences from Command Source

| Feature | Command | File |
|---------|---------|------|
| Trigger | Timer (interval_ms) | File change (inotify) |
| Latency | Up to interval_ms | ~instant (debounce_ms) |
| CPU Usage | Spawns process periodically | Idle until file changes |
| Use Case | Active monitoring (top, sensors) | Event-driven status |

## Integration with Other Sources

The file watcher is completely independent from other source types:
- Command sources still use timers
- Socket/Fifo/DBus sources (when implemented) will use their own mechanisms
- All converge on the same AppEvent system for UI updates

## Error Scenarios

1. **File doesn't exist**: Watches parent dir, waits for creation
2. **Permission denied**: Logs error, item shows last known state
3. **File deleted while watching**: inotify sends delete event, can re-watch
4. **File too large**: Currently no limit, reads entire file (TODO: add size check)
5. **Malformed XML**: Parser handles gracefully, shows error state
