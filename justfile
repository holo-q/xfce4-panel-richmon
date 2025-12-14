# Richmon - XFCE4 Panel Plugin
# Run `just` to see available recipes
#
# BUILD ARCHITECTURE:
# Rustc's cdylib output hides C symbols, but XFCE panel needs xfce_panel_module_construct
# exposed via dlsym(). Solution: Build Rust staticlib, then GCC links everything.
# This pattern is from xfce4-rss-plugin (Rust reference implementation).

set shell := ["bash", "-c"]

plugin_dir := "/usr/lib/xfce4/panel/plugins"
desktop_dir := "/usr/share/xfce4/panel/plugins"

# List recipes
default:
    @just --list

# Build debug (Rust staticlib only - use link-debug for full plugin)
build:
    cargo build

# Build release (Rust staticlib only - use link-release for full plugin)
release:
    cargo build --release

# Link final plugin .so (debug)
# --whole-archive needed for Rust staticlib so constructor symbol is included
link-debug: build
    gcc -Wall -shared -fPIC -o target/debug/librichmon.so plugin.c \
        -Wl,--whole-archive target/debug/librichmon.a -Wl,--no-whole-archive \
        $(pkg-config --cflags --libs libxfce4panel-2.0 gtk+-3.0)

# Link final plugin .so (release)
# --whole-archive needed for Rust staticlib so constructor symbol is included
link-release: release
    gcc -Wall -shared -fPIC -O2 -o target/release/librichmon.so plugin.c \
        -Wl,--whole-archive target/release/librichmon.a -Wl,--no-whole-archive \
        $(pkg-config --cflags --libs libxfce4panel-2.0 gtk+-3.0)

# Full build (Rust + GCC link)
full-debug: link-debug

# Full release build (Rust + GCC link)
full-release: link-release

# Install plugin (requires sudo)
install: link-release
    sudo install -Dm755 target/release/librichmon.so {{plugin_dir}}/librichmon.so
    sudo install -Dm644 richmon.desktop {{desktop_dir}}/richmon.desktop
    xfce4-panel -r
    @echo "Installed! Add 'Rich Monitor' to your panel."

# Uninstall plugin
uninstall:
    sudo rm -f {{plugin_dir}}/librichmon.so
    sudo rm -f {{desktop_dir}}/richmon.desktop
    @echo "Uninstalled."

# Reinstall (uninstall + install)
reinstall: uninstall install

# Watch and rebuild on changes
watch:
    cargo watch -x build

# Run tests
test:
    cargo test

# Check types
check:
    cargo check

# Format code
fmt:
    cargo fmt

# Lint
lint:
    cargo clippy

# Clean build artifacts
clean:
    cargo clean

# Import genmon config to richmon JSON
import-genmon id:
    @echo "Importing genmon config for {{id}}..."
    @xfconf-query -c xfce4-panel -p /plugins/{{id}}/command 2>/dev/null || echo "(no command)"
    @echo "TODO: Full import not yet implemented in CLI"

# View plugin logs
logs:
    journalctl -f -t xfce4-panel | grep -i richmon

# Restart panel manually if needed
restart:
    xfce4-panel -r
