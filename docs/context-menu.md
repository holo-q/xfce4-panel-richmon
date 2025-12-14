# Context Menu Support

One of the key differentiators of xfce4-panel-richmon from genmon is the ability to display rich context menus on right-click. This feature allows you to create interactive panels with multiple actions accessible through a familiar right-click interface.

## Overview

Context menus are defined using the `<menu>` XML tag in command output. When a menu is defined, right-clicking the panel widget will display a GTK menu with all configured items. Menu items can execute shell commands, display icons, show confirmation dialogs, and be organized into submenus.

## XML Format

```xml
<menu>
  <item label="Action Name" cmd="shell-command" [icon="icon-name"] [confirm="Confirmation message"]/>
  <separator/>
  <submenu label="Submenu Name">
    <item label="Nested Action" cmd="shell-command"/>
  </submenu>
</menu>
```

## Menu Elements

### `<item>` - Action Item

An actionable menu item that executes a shell command when clicked.

**Attributes:**
- `label` (required): Text displayed in the menu
- `cmd` (required): Shell command to execute when activated
- `icon` (optional): Icon name from the system theme
- `confirm` (optional): Confirmation dialog message to show before executing

**Examples:**

```xml
<!-- Simple action -->
<item label="Refresh" cmd="pkill -USR1 xfce4-panel"/>

<!-- With icon -->
<item label="Open Terminal" cmd="xfce4-terminal" icon="utilities-terminal"/>

<!-- With confirmation -->
<item label="Delete" cmd="rm -rf /tmp/cache" confirm="Really delete cache?"/>

<!-- All features -->
<item label="Shutdown"
      cmd="systemctl poweroff"
      icon="system-shutdown"
      confirm="Really shutdown the system?"/>
```

### `<separator/>` - Visual Divider

A horizontal line that visually separates menu sections.

**Example:**

```xml
<item label="Copy" cmd="xclip ..."/>
<separator/>
<item label="Settings" cmd="xfce4-settings"/>
```

### `<submenu>` - Nested Menu

A menu item that opens a submenu containing more items.

**Attributes:**
- `label` (required): Text displayed for the submenu

**Example:**

```xml
<submenu label="Power">
  <item label="Suspend" cmd="systemctl suspend"/>
  <item label="Reboot" cmd="systemctl reboot"/>
  <item label="Shutdown" cmd="systemctl poweroff"/>
</submenu>
```

## Complete Example

Here's a complete example showing all features:

```xml
<txt>System</txt>
<icon>utilities-system-monitor</icon>
<tool>Right-click for options</tool>
<menu>
  <!-- Quick actions with icons -->
  <item label="Refresh" cmd="pkill -USR1 xfce4-panel" icon="view-refresh"/>
  <item label="System Monitor" cmd="xfce4-taskmanager" icon="utilities-system-monitor"/>

  <separator/>

  <!-- Submenu for related actions -->
  <submenu label="Power Options">
    <item label="Lock Screen" cmd="xflock4" icon="system-lock-screen"/>
    <item label="Suspend" cmd="systemctl suspend" icon="system-suspend" confirm="Suspend?"/>
    <item label="Reboot" cmd="systemctl reboot" icon="system-reboot" confirm="Reboot?"/>
    <item label="Shutdown" cmd="systemctl poweroff" icon="system-shutdown" confirm="Shutdown?"/>
  </submenu>

  <separator/>

  <!-- Actions that show information -->
  <submenu label="System Info">
    <item label="Kernel" cmd="notify-send 'Kernel' \"\$(uname -r)\""/>
    <item label="Disk Usage" cmd="xfce4-terminal -e 'df -h'"/>
    <item label="Memory" cmd="notify-send 'Memory' \"\$(free -h | grep Mem)\""/>
  </submenu>

  <separator/>

  <!-- Clipboard action -->
  <item label="Copy IP"
        cmd="hostname -I | xclip -selection clipboard && notify-send 'Copied IP'"
        icon="edit-copy"/>
</menu>
```

## Command Execution

Commands are executed using `sh -c`, which means:
- Full shell syntax is supported (pipes, redirects, &&, ||, etc.)
- Environment variables are expanded
- Commands run in the background (fire-and-forget)
- No output is captured (use `notify-send` or write to files to show results)

**Shell Syntax Examples:**

```xml
<!-- Pipe chain -->
<item label="Save Logs" cmd="journalctl -n 100 | tee ~/logs.txt"/>

<!-- Multiple commands -->
<item label="Backup" cmd="tar czf ~/backup.tar.gz ~/data && notify-send 'Backup Complete'"/>

<!-- Conditional execution -->
<item label="Check Updates" cmd="apt update && apt list --upgradable | notify-send 'Updates'"/>

<!-- Environment variables -->
<item label="Home Dir" cmd="notify-send 'Home' \"$HOME\""/>
```

## Icon Names

Icons are loaded from the system theme using standard icon names. Common categories:

**Actions:**
- `view-refresh`, `edit-copy`, `edit-paste`, `edit-delete`
- `document-new`, `document-open`, `document-save`

**Applications:**
- `utilities-terminal`, `utilities-system-monitor`
- `preferences-system`, `system-file-manager`

**System:**
- `system-lock-screen`, `system-suspend`, `system-reboot`, `system-shutdown`

**Status:**
- `dialog-information`, `dialog-warning`, `dialog-error`

**Media:**
- `media-playback-start`, `media-playback-pause`, `media-playback-stop`

Find available icons: `/usr/share/icons/` or use `gtk-icon-browser`

## Confirmation Dialogs

When the `confirm` attribute is present, clicking the menu item shows a modal dialog with:
- The confirmation message
- OK and Cancel buttons
- The command only executes if OK is clicked

**Best Practices:**

```xml
<!-- Destructive actions should always confirm -->
<item label="Delete All" cmd="rm -rf ~/cache/*" confirm="Delete all cache files?"/>
<item label="Factory Reset" cmd="reset.sh" confirm="This will erase all data. Continue?"/>

<!-- System power actions should confirm -->
<item label="Reboot" cmd="systemctl reboot" confirm="Reboot the system?"/>

<!-- Potentially expensive operations -->
<item label="Full Backup" cmd="backup-all.sh" confirm="Start full backup? This may take a while."/>
```

## Integration with Other Features

Context menus work alongside other richmon features:

```xml
<!-- Menu + Click command + Tooltip -->
<txt>Network</txt>
<icon>network-wireless</icon>
<tool>Click: toggle WiFi\nRight-click: options</tool>
<txtclick>nmcli radio wifi toggle</txtclick>
<menu>
  <item label="WiFi Settings" cmd="nm-connection-editor"/>
  <item label="Connect to VPN" cmd="openvpn --config ~/vpn.ovpn"/>
</menu>

<!-- Menu + Live streams -->
<txt>Volume: {{volume}}%</txt>
<stream type="dbus" path="/org/pulseaudio" interface="org.PulseAudio" signal="VolumeChanged"/>
<menu>
  <item label="Mute" cmd="pactl set-sink-mute @DEFAULT_SINK@ toggle"/>
  <item label="Volume +10%" cmd="pactl set-sink-volume @DEFAULT_SINK@ +10%"/>
  <item label="Volume -10%" cmd="pactl set-sink-volume @DEFAULT_SINK@ -10%"/>
  <item label="Mixer" cmd="pavucontrol" icon="multimedia-volume-control"/>
</menu>

<!-- Menu + Popover -->
<txt>CPU</txt>
<popover delay="500">
  <txt>CPU: {{usage}}%</txt>
  <txt>Temp: {{temp}}°C</txt>
</popover>
<menu>
  <item label="Task Manager" cmd="xfce4-taskmanager"/>
  <item label="Kill Process" cmd="xkill" icon="process-stop"/>
</menu>
```

## Shell Script Pattern

For complex menus, generate the XML from a shell script:

```bash
#!/bin/bash
# wifi-menu.sh - Dynamic WiFi menu

# Get current WiFi status
STATUS=$(nmcli -t -f WIFI general)
SSID=$(nmcli -t -f ACTIVE,SSID dev wifi | grep '^yes' | cut -d: -f2)

# Display current status
echo "<txt>WiFi: ${SSID:-Off}</txt>"
echo "<icon>network-wireless</icon>"

# Build menu
echo "<menu>"

if [ "$STATUS" = "enabled" ]; then
  echo "  <item label=\"Disable WiFi\" cmd=\"nmcli radio wifi off\" icon=\"network-wireless-offline\"/>"
else
  echo "  <item label=\"Enable WiFi\" cmd=\"nmcli radio wifi on\" icon=\"network-wireless\"/>"
fi

echo "  <separator/>"
echo "  <submenu label=\"Connect to Network\">"

# List available networks
nmcli -t -f SSID dev wifi list | sort -u | while read -r network; do
  [ -z "$network" ] && continue
  echo "    <item label=\"$network\" cmd=\"nmcli dev wifi connect '$network'\"/>"
done

echo "  </submenu>"
echo "  <separator/>"
echo "  <item label=\"Network Settings\" cmd=\"nm-connection-editor\" icon=\"preferences-system-network\"/>"
echo "</menu>"
```

Configure in richmon:

```json
{
  "id": "wifi",
  "source": {
    "Command": {
      "command": "~/scripts/wifi-menu.sh",
      "interval_ms": 5000
    }
  },
  "format": "{{output}}"
}
```

## Testing

Use the provided test script to verify context menu functionality:

```bash
./test-context-menu.sh
```

This demonstrates:
- Simple items with commands
- Items with icons
- Items with confirmation dialogs
- Separators
- Nested submenus
- Complex shell commands

## Architecture

### Implementation Details

Context menus are implemented in `/home/nuck/Workspace/Plugins/xfce4-panel-richmon/src/ui/context_menu.rs`:

1. **Parsing**: The `Parser` in `src/output/parser.rs` extracts `<menu>` tags into `MenuDef` structures
2. **Storage**: `PanelWidget` stores the current `MenuDef` in a `Rc<RefCell<Option<MenuDef>>>`
3. **Building**: `ContextMenu::build()` converts `MenuDef` to a `gtk::Menu` with all items
4. **Display**: Right-click events trigger `ContextMenu::popup()` to show the menu
5. **Execution**: Menu item activation calls `CommandRunner::spawn_click()` to run commands

### Key Components

- **MenuDef**: Struct containing vector of MenuItems
- **MenuItem**: Enum with three variants (Action, Separator, Submenu)
- **ContextMenu**: Builder that creates GTK menus from MenuDef
- **PanelWidget**: Handles right-click events and menu display

### GTK Details

- Icons are added by packing `gtk::Image` and `gtk::Label` in `gtk::Box` (GTK3 rust bindings don't expose ImageMenuItem)
- Confirmation dialogs use `gtk::MessageDialog` with OK/Cancel buttons
- Menu positioning uses `popup_easy()` to show at cursor position
- Submenus are created recursively using the same builder logic

## Comparison with Genmon

| Feature | Genmon | Richmon |
|---------|--------|---------|
| Right-click menu | No (shows panel menu) | Yes (custom menus) |
| Menu icons | - | Yes (theme icons) |
| Confirmation dialogs | - | Yes (per-item) |
| Submenus | - | Yes (nested) |
| Menu separators | - | Yes |
| Shell command execution | - | Yes (full shell syntax) |

The context menu feature makes richmon suitable for:
- Quick action launchers
- System control panels
- Application menus
- Dynamic option lists
- Multi-function widgets

## Best Practices

1. **Keep menus focused**: 5-10 items max per menu level
2. **Use icons consistently**: Either all items have icons or none
3. **Group related actions**: Use submenus and separators
4. **Confirm destructive actions**: Always use `confirm` for dangerous commands
5. **Provide feedback**: Use `notify-send` for command results
6. **Handle errors gracefully**: Add `|| notify-send 'Error' 'Command failed'`
7. **Test commands**: Verify commands work before adding to menu
8. **Use meaningful labels**: Describe what the action does, not how

## Troubleshooting

**Menu doesn't appear:**
- Verify `<menu>` tag is properly closed
- Check that items have both `label` and `cmd` attributes
- Look for XML parsing errors in panel logs

**Icons not showing:**
- Verify icon name exists in theme
- Use `gtk-icon-browser` to find correct names
- Icons are optional - menu works without them

**Commands not executing:**
- Test command in terminal first
- Escape special characters in XML (use `&quot;` for quotes)
- Check that command exists in PATH
- Use absolute paths for scripts

**Confirmation dialog not showing:**
- Verify `confirm` attribute has a value
- Message should be a question
- Use for destructive actions only

## Future Enhancements

Planned features for context menus:
- Dynamic menu generation (rebuild on each right-click)
- Radio/checkbox menu items
- Menu item enable/disable state
- Keyboard accelerators
- Custom icons from files
- Menu item tooltips
