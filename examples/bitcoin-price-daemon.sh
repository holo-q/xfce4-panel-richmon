#!/bin/bash
# Bitcoin Price Daemon - Example background process for richmon
#
# This daemon fetches Bitcoin price every 30 seconds and writes it to a file.
# Richmon watches the file and updates the panel instantly when it changes.
#
# Usage:
#   1. Start this daemon: ./bitcoin-price-daemon.sh &
#   2. Configure richmon to watch /tmp/richmon-btc

OUTPUT_FILE="/tmp/richmon-btc"
FETCH_INTERVAL=30  # seconds

# Function to fetch Bitcoin price from CoinGecko API
fetch_btc_price() {
    local price
    price=$(curl -s 'https://api.coingecko.com/api/v3/simple/price?ids=bitcoin&vs_currencies=usd' \
        | grep -oP '"usd":\K[0-9.]+')

    if [[ -z "$price" ]]; then
        echo "error"
    else
        printf "%.0f" "$price"
    fi
}

# Function to get price change indicator
get_price_change() {
    local current="$1"
    local previous="$2"

    if [[ -z "$previous" ]] || [[ "$previous" == "error" ]]; then
        echo "○"  # neutral
    elif (( $(echo "$current > $previous" | bc -l) )); then
        echo "↗"  # up
    elif (( $(echo "$current < $previous" | bc -l) )); then
        echo "↘"  # down
    else
        echo "→"  # same
    fi
}

# Function to get color based on price change
get_color() {
    local current="$1"
    local previous="$2"

    if [[ -z "$previous" ]] || [[ "$previous" == "error" ]]; then
        echo "#ffffff"  # white
    elif (( $(echo "$current > $previous" | bc -l) )); then
        echo "#00ff00"  # green
    elif (( $(echo "$current < $previous" | bc -l) )); then
        echo "#ff0000"  # red
    else
        echo "#ffff00"  # yellow
    fi
}

# Cleanup on exit
cleanup() {
    echo "Stopping Bitcoin price daemon..."
    rm -f "$OUTPUT_FILE"
    exit 0
}

trap cleanup SIGINT SIGTERM

echo "Bitcoin price daemon starting..."
echo "Writing to: $OUTPUT_FILE"
echo "Update interval: ${FETCH_INTERVAL}s"
echo "Press Ctrl+C to stop"
echo

previous_price=""

while true; do
    # Fetch current price
    current_price=$(fetch_btc_price)

    if [[ "$current_price" == "error" ]]; then
        # API error - show error state
        cat > "$OUTPUT_FILE" <<EOF
<txt><span color='#ff0000'>BTC: API Error</span></txt>
<tool>Failed to fetch Bitcoin price from CoinGecko</tool>
<menu>
  <item label="Refresh Now" exec="pkill -USR1 -f bitcoin-price-daemon" />
  <item label="Open CoinGecko" exec="xdg-open 'https://www.coingecko.com/en/coins/bitcoin'" />
  <separator />
  <item label="Stop Daemon" exec="pkill -f bitcoin-price-daemon" />
</menu>
EOF
    else
        # Get price change indicator and color
        indicator=$(get_price_change "$current_price" "$previous_price")
        color=$(get_color "$current_price" "$previous_price")

        # Format price with thousands separator
        formatted_price=$(printf "%'d" "$current_price")

        # Write to file (richmon will pick this up instantly via inotify)
        cat > "$OUTPUT_FILE" <<EOF
<txt><span color='$color' weight='bold'>₿ \$$formatted_price $indicator</span></txt>
<tool>Bitcoin Price (USD)
Current: \$$formatted_price
$([ -n "$previous_price" ] && [ "$previous_price" != "error" ] && echo "Previous: \$$previous_price")
Last updated: $(date '+%H:%M:%S')

Click to open CoinGecko</tool>
<click>xdg-open 'https://www.coingecko.com/en/coins/bitcoin'</click>
<menu>
  <item label="Refresh Now" exec="pkill -USR1 -f bitcoin-price-daemon" />
  <separator />
  <item label="📈 CoinGecko" exec="xdg-open 'https://www.coingecko.com/en/coins/bitcoin'" />
  <item label="📊 TradingView" exec="xdg-open 'https://www.tradingview.com/symbols/BTCUSD/'" />
  <separator />
  <item label="Stop Daemon" exec="pkill -f bitcoin-price-daemon" />
</menu>
EOF

        echo "[$(date '+%H:%M:%S')] BTC: \$$formatted_price $indicator"
        previous_price="$current_price"
    fi

    # Wait for next update
    sleep "$FETCH_INTERVAL"
done
