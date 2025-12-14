#!/bin/bash
# Test script demonstrating richmon context menu support
#
# This script shows how to use the <menu> tag to create right-click
# context menus in the xfce4-panel-richmon plugin.
#
# Features demonstrated:
# - Simple menu items with commands
# - Menu items with icons from theme
# - Menu items with confirmation dialogs
# - Separators
# - Nested submenus

cat << 'EOF'
<txt>System Monitor</txt>
<icon>utilities-system-monitor</icon>
<tool>Right-click for options</tool>
<menu>
  <item label="Refresh Now" cmd="pkill -USR1 xfce4-panel" icon="view-refresh"/>
  <item label="Open System Monitor" cmd="xfce4-taskmanager" icon="utilities-system-monitor"/>
  <separator/>
  <submenu label="Power Options">
    <item label="Lock Screen" cmd="xflock4" icon="system-lock-screen"/>
    <item label="Suspend" cmd="systemctl suspend" icon="system-suspend" confirm="Suspend the system?"/>
    <item label="Reboot" cmd="systemctl reboot" icon="system-reboot" confirm="Really reboot the system?"/>
    <item label="Shutdown" cmd="systemctl poweroff" icon="system-shutdown" confirm="Really shutdown the system?"/>
  </submenu>
  <separator/>
  <submenu label="System Info">
    <item label="Kernel Version" cmd="notify-send 'Kernel' \"\$(uname -r)\"" icon="dialog-information"/>
    <item label="Disk Usage" cmd="xfce4-terminal -e 'df -h'" icon="drive-harddisk"/>
    <item label="Memory Usage" cmd="notify-send 'Memory' \"\$(free -h | grep Mem)\"" icon="dialog-information"/>
    <item label="CPU Info" cmd="notify-send 'CPU' \"\$(lscpu | grep 'Model name')\"" icon="dialog-information"/>
  </submenu>
  <separator/>
  <item label="Copy IP Address" cmd="hostname -I | tr -d '\n' | xclip -selection clipboard && notify-send 'Copied' 'IP address copied to clipboard'" icon="edit-copy"/>
</menu>
EOF

echo ""
echo "=== Context Menu Features ==="
echo ""
echo "XML Format:"
echo "  <menu>"
echo "    <item label=\"Label\" cmd=\"command\" [icon=\"icon-name\"] [confirm=\"message\"/>"
echo "    <separator/>"
echo "    <submenu label=\"Label\">"
echo "      <item ... />"
echo "    </submenu>"
echo "  </menu>"
echo ""
echo "Attributes:"
echo "  - label:   Text shown in menu (required)"
echo "  - cmd:     Shell command to execute (required)"
echo "  - icon:    Icon name from theme (optional)"
echo "  - confirm: Confirmation dialog message (optional)"
echo ""
echo "Usage:"
echo "  1. Configure a monitor item to use this script"
echo "  2. Left-click the icon/text runs txtclick/click/iconclick command"
echo "  3. Right-click the icon/text shows the context menu"
echo "  4. Menu items run their commands when activated"
echo "  5. Items with 'confirm' show a dialog before executing"
echo ""
echo "Example Configuration:"
echo "  {"
echo "    \"id\": \"sysmenu\","
echo "    \"source\": {"
echo "      \"Command\": {"
echo "        \"command\": \"$0\","
echo "        \"interval_ms\": 60000"
echo "      }"
echo "    },"
echo "    \"format\": \"{{output}}\""
echo "  }"
echo ""
