# Test Setup Summary

## Current Configuration

**Plugin ID**: 21
**Config File**: `/home/nuck/.config/xfce4/panel/richmon-21.json`

## Test Items

### 1. Hello World Test
- **ID**: hello
- **Command**: `echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>'`
- **Interval**: 2000ms (2 seconds)
- **Expected**: Displays "Hello Richmon!" with tooltip "Test Plugin Active"

### 2. Live Clock Test
- **ID**: datetime
- **Command**: `date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>'`
- **Interval**: 1000ms (1 second)
- **Expected**: Displays current time (e.g., "02:19:25") with full date in tooltip

## Verification Steps

1. **Check config exists**:
   ```bash
   cat ~/.config/xfce4/panel/richmon-21.json
   ```

2. **Test commands manually**:
   ```bash
   echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>'
   date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>'
   ```

3. **Restart panel**:
   ```bash
   xfce4-panel --restart
   ```

4. **Check panel for plugin**: Look for the richmon plugin in your XFCE panel

## What Should Happen

The richmon plugin should display two items:
1. Static text "Hello Richmon!" that refreshes every 2 seconds
2. A live clock showing HH:MM:SS that updates every second

Both items should show tooltips when you hover over them.

## Next Steps

Once basic command execution is verified working:
- Test with more complex commands (CPU usage, network stats, etc.)
- Test file watching functionality
- Test click handlers
- Test custom CSS styling
- Add progress bar support
- Implement socket/FIFO/D-Bus sources

## Common Issues

### Plugin not visible
- Check plugin is added to panel: `xfconf-query -c xfce4-panel -lv | grep richmon`
- Ensure `.so` file is in `/usr/lib/xfce4/panel/plugins/`

### No output shown
- Check config file syntax is valid JSON
- Verify commands work in terminal
- Check panel logs for errors

### Config being overwritten
- Make sure to edit the correct file (richmon-21.json, not richmon-1.json)
- Panel may save empty config on first load if file doesn't exist
- Always restart panel after config changes
