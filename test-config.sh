#!/bin/bash
# Test script to verify richmon command execution

echo "=== Testing Richmon Config ==="
echo ""

echo "Config file location:"
echo "~/.config/xfce4/panel/richmon-21.json"
echo ""

echo "Config contents:"
cat ~/.config/xfce4/panel/richmon-21.json
echo ""

echo "=== Testing Commands ==="
echo ""

echo "Test 1 - Hello command:"
echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>'
echo ""

echo "Test 2 - Date command:"
date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>'
echo ""

echo "=== Plugin Status ==="
xfconf-query -c xfce4-panel -lv | grep richmon
echo ""

echo "Done! The plugin should now display:"
echo "  - 'Hello Richmon!' (updating every 2 seconds)"
echo "  - Current time in HH:MM:SS format (updating every 1 second)"
