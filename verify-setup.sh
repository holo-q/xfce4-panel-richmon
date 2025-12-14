#!/bin/bash
# Verification script for richmon test setup

set -e

echo "======================================"
echo "  Richmon Plugin Verification"
echo "======================================"
echo ""

# Colors
GREEN='\033[0;32m'
RED='\033[0;31m'
YELLOW='\033[1;33m'
NC='\033[0m' # No Color

# Check 1: Plugin registration
echo -n "1. Plugin registered in XFCE panel... "
if xfconf-query -c xfce4-panel -lv | grep -q "richmon"; then
    PLUGIN_ID=$(xfconf-query -c xfce4-panel -lv | grep richmon | awk '{print $1}' | sed 's/\/plugins\///')
    echo -e "${GREEN}✓${NC} (ID: $PLUGIN_ID)"
else
    echo -e "${RED}✗${NC} Plugin not found in panel config!"
    exit 1
fi

# Check 2: Shared object exists
echo -n "2. Plugin library installed... "
if [ -f "/usr/lib/xfce4/panel/plugins/librichmon.so" ]; then
    echo -e "${GREEN}✓${NC}"
else
    echo -e "${RED}✗${NC} /usr/lib/xfce4/panel/plugins/librichmon.so not found!"
    exit 1
fi

# Check 3: Config file exists
CONFIG_FILE="$HOME/.config/xfce4/panel/richmon-${PLUGIN_ID//plugin-/}.json"
echo -n "3. Config file exists... "
if [ -f "$CONFIG_FILE" ]; then
    echo -e "${GREEN}✓${NC} ($CONFIG_FILE)"
else
    echo -e "${YELLOW}⚠${NC} Config file not found at: $CONFIG_FILE"
    echo "   Creating default test config..."
    cat > "$CONFIG_FILE" << 'EOF'
{
  "items": [
    {
      "id": "hello",
      "source": {
        "type": "command",
        "command": "echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>'",
        "interval_ms": 2000
      }
    },
    {
      "id": "datetime",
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
EOF
    echo -e "   ${GREEN}✓${NC} Created test config"
fi

# Check 4: Config is valid JSON
echo -n "4. Config is valid JSON... "
if python3 -m json.tool "$CONFIG_FILE" > /dev/null 2>&1; then
    echo -e "${GREEN}✓${NC}"
else
    echo -e "${RED}✗${NC} Invalid JSON in config file!"
    exit 1
fi

# Check 5: Test commands work
echo -n "5. Test commands execute... "
if echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>' > /dev/null 2>&1 && \
   date '+<txt>%H:%M:%S</txt><tool>%A, %B %d, %Y</tool>' > /dev/null 2>&1; then
    echo -e "${GREEN}✓${NC}"
else
    echo -e "${RED}✗${NC} Commands failed to execute!"
    exit 1
fi

# Summary
echo ""
echo "======================================"
echo "  Summary"
echo "======================================"
echo ""
echo "Plugin ID:     $PLUGIN_ID"
echo "Config file:   $CONFIG_FILE"
echo ""
echo "Test items configured:"
echo "  1. 'Hello Richmon!' (2s interval)"
echo "  2. Live clock HH:MM:SS (1s interval)"
echo ""
echo -e "${GREEN}All checks passed!${NC}"
echo ""
echo "To see the plugin in action:"
echo "  1. Restart panel: xfce4-panel --restart"
echo "  2. Look for richmon plugin in your panel"
echo "  3. Hover over items to see tooltips"
echo ""
echo "Sample output:"
echo "  - Hello: $(echo '<txt>Hello Richmon!</txt><tool>Test Plugin Active</tool>' | sed -E 's/<[^>]+>//g')"
echo "  - Clock: $(date '+%H:%M:%S')"
echo ""
