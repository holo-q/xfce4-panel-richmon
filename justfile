# Richmon - XFCE4 Panel Plugin
#
# BUILD ARCHITECTURE:
# Rustc's cdylib hides C symbols, but XFCE panel needs xfce_panel_module_construct
# exposed via dlsym(). Solution: Build Rust staticlib, then GCC links everything.

set shell := ["bash", "-c"]

local_plugin_dir := env_var("HOME") + "/.local/lib/xfce4/panel/plugins"
local_desktop_dir := env_var("HOME") + "/.local/share/xfce4/panel/plugins"
workspace := env_var("HOME") + "/Workspace"

# Build, link, validate, install to local, restart panel
install: build validate-symbols
    install -Dm755 target/release/librichmon.so {{local_plugin_dir}}/librichmon.so
    install -Dm644 richmon.desktop {{local_desktop_dir}}/richmon.desktop
    xfce4-panel -r

# Build and link (no install)
build:
    cargo build --release
    gcc -Wall -shared -fPIC -O2 -o target/release/librichmon.so plugin.c \
        -Wl,--whole-archive target/release/librichmon.a -Wl,--no-whole-archive \
        $(pkg-config --cflags --libs libxfce4panel-2.0 gtk+-3.0)

# Validate plugin .so has no unresolved xfce symbols
# CRITICAL: dlopen() fails BEFORE any Rust code runs - catch at build time!
validate-symbols:
    nu {{workspace}}/Lib/validate-xfce-plugin.nu target/release/librichmon.so

# View plugin logs
logs:
    journalctl -f -t xfce4-panel | grep -i richmon

# Clean build artifacts
clean:
    cargo clean

# Run tests
test:
    cargo test
