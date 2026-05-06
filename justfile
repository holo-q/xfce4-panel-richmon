# Richmon - Hobar Panel Plugin
#
# BUILD ARCHITECTURE:
# Rustc's cdylib hides C symbols, but XFCE panel needs xfce_panel_module_construct
# exposed via dlsym(). Solution: Build Rust staticlib, then GCC links everything.

set shell := ["bash", "-c"]

local_plugin_dir := env_var("HOME") + "/.local/lib/xfce4/panel/plugins"
local_desktop_dir := env_var("HOME") + "/.local/share/xfce4/panel/plugins"
workspace := env_var("HOME") + "/Workspace"

# List recipes
default:
    @just --list

# Build debug (Rust staticlib only - use link-debug for full plugin)
build:
    /usr/bin/cargo build

# Build release (Rust staticlib only - use link-release for full plugin)
release:
    /usr/bin/cargo build --release

# Link final plugin .so (debug)
link-debug: build
    gcc -Wall -shared -fPIC -o target/debug/librichmon.so plugin.c \
        -Wl,--whole-archive target/debug/librichmon.a -Wl,--no-whole-archive \
        $(pkg-config --cflags --libs libxfce4panel-2.0 gtk+-3.0)

# Link final plugin .so (release)
link-release: release
    gcc -Wall -shared -fPIC -O2 -o target/release/librichmon.so plugin.c \
        -Wl,--whole-archive target/release/librichmon.a -Wl,--no-whole-archive \
        $(pkg-config --cflags --libs libxfce4panel-2.0 gtk+-3.0)

# Validate plugin .so has no unresolved xfce symbols
# CRITICAL: dlopen() fails BEFORE any Rust code runs - catch at build time!
validate-symbols:
    nu {{workspace}}/Lib/validate-xfce-plugin.nu target/release/librichmon.so

# Full debug build (Rust + GCC link)
full-debug: link-debug

# Full release build (Rust + GCC link)
full-release: link-release

# Install plugin (validates symbols before installing to prevent crash loops)
install: link-release validate-symbols
    install -Dm755 target/release/librichmon.so {{local_plugin_dir}}/librichmon.so
    install -Dm644 richmon.desktop {{local_desktop_dir}}/richmon.desktop
    xfce4-panel -r

# View plugin logs
logs:
    journalctl -f -t xfce4-panel | grep -i richmon

# Clean build artifacts
clean:
    /usr/bin/cargo clean

# Run tests
test:
    /usr/bin/cargo test

# Check types
check:
    /usr/bin/cargo check
