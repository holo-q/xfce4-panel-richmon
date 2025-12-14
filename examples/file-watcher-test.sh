#!/bin/bash
# File Watcher Test Script for Richmon
#
# This script demonstrates the file watching capability by writing
# different formats to a test file and observing instant updates.

set -e

TEST_FILE="/tmp/richmon-filewatcher-test"
CONFIG_FILE="$HOME/.config/xfce4/panel/richmon-filetest.json"

echo "=== Richmon File Watcher Test ==="
echo

# Create test config
echo "Creating test configuration..."
mkdir -p "$(dirname "$CONFIG_FILE")"
cat > "$CONFIG_FILE" <<'EOF'
{
  "items": [
    {
      "id": "filetest",
      "source": {
        "type": "file",
        "path": "/tmp/richmon-filewatcher-test",
        "debounce_ms": 100
      }
    }
  ],
  "use_label": false,
  "single_row": true
}
EOF

echo "Config created at: $CONFIG_FILE"
echo

# Instructions
cat <<'EOF'
INSTRUCTIONS:
1. Load this config in richmon (or restart richmon to pick it up)
2. Watch the panel as this script updates the test file
3. You should see instant updates (within 100ms of each write)

Press ENTER to start the test...
EOF
read -r

echo "Starting file updates..."
echo

# Test 1: Simple text
echo "Test 1: Simple text update"
echo "<txt>Test 1: Hello</txt>" > "$TEST_FILE"
sleep 2

# Test 2: Text with icon
echo "Test 2: Text with icon"
echo "<txt>📊 Status</txt>" > "$TEST_FILE"
sleep 2

# Test 3: Multiple elements
echo "Test 3: Multiple elements"
cat > "$TEST_FILE" <<'EOF'
<txt>CPU</txt>
<txt> 45%</txt>
EOF
sleep 2

# Test 4: Tooltip
echo "Test 4: With tooltip"
echo "<txt>Hover me</txt><tool>This is a tooltip!</tool>" > "$TEST_FILE"
sleep 2

# Test 5: Styled text
echo "Test 5: Styled text"
echo "<txt><span color='#00ff00' weight='bold'>SUCCESS</span></txt>" > "$TEST_FILE"
sleep 2

# Test 6: Rapid updates (tests debouncing)
echo "Test 6: Rapid updates (debounce test)"
for i in {1..20}; do
    echo "<txt>Burst $i</txt>" > "$TEST_FILE"
    sleep 0.02  # 20ms between writes
done
echo "  (You should have seen only the last value due to 100ms debounce)"
sleep 2

# Test 7: Real-world example - system stats
echo "Test 7: Live system stats (5 updates)"
for i in {1..5}; do
    LOAD=$(uptime | awk -F'load average:' '{print $2}' | awk '{print $1}' | tr -d ',')
    MEM=$(free -h | awk '/^Mem:/ {print $3}')
    echo "<txt>Load: $LOAD | Mem: $MEM</txt>" > "$TEST_FILE"
    sleep 1
done

# Test 8: File deletion and recreation
echo "Test 8: File deletion and recreation"
rm -f "$TEST_FILE"
echo "  (File deleted - watcher should be watching parent dir)"
sleep 2
echo "<txt>Recreated!</txt>" > "$TEST_FILE"
echo "  (File recreated - should appear instantly)"
sleep 2

# Test 9: Menu example
echo "Test 9: Context menu example"
cat > "$TEST_FILE" <<'EOF'
<txt>Right-click me</txt>
<menu>
  <item label="Option 1" exec="notify-send 'Option 1 clicked'" />
  <item label="Option 2" exec="notify-send 'Option 2 clicked'" />
  <separator />
  <item label="Quit Test" exec="pkill -f file-watcher-test" />
</menu>
EOF
sleep 3

# Test 10: Final cleanup
echo "Test 10: Cleanup"
echo "<txt>Test Complete ✓</txt>" > "$TEST_FILE"
sleep 2

echo
echo "=== Test Complete ==="
echo
echo "The test file will remain at: $TEST_FILE"
echo "The config file is at: $CONFIG_FILE"
echo
echo "You can manually update the file to see instant updates:"
echo "  echo '<txt>Manual Update</txt>' > $TEST_FILE"
echo
echo "To clean up:"
echo "  rm $TEST_FILE $CONFIG_FILE"
