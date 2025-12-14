//! Build script for richmon XFCE4 panel plugin
//!
//! NOTE: This build script is SIMPLIFIED because the final plugin .so is created
//! by GCC in a post-build step (see justfile), not by rustc.
//!
//! ARCHITECTURE (learned the hard way):
//! - Rustc's cdylib output HIDES C symbols like xfce_panel_module_construct
//! - The XFCE panel wrapper needs this symbol exported for dlsym()
//! - Solution: Build Rust as staticlib, then use GCC to link everything:
//!   gcc -shared -o librichmon.so plugin.c -L. librichmon.a $(pkg-config ...)
//!
//! This pattern is from xfce4-rss-plugin (Rust) which works identically.

fn main() {
    // Just rebuild tracking - actual compilation is in justfile
    println!("cargo:rerun-if-changed=plugin.c");
    println!("cargo:rerun-if-changed=plugin.h");
}
