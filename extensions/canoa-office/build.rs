//! Gives the add-in the names of its brand, and the linker which runtime the DLL carries.

#[allow(
    dead_code,
    reason = "a shared reader: this script needs only the names"
)]
#[path = "../../crates/canoa/build/emit.rs"]
mod emit;
#[allow(
    dead_code,
    reason = "a shared reader: this script needs only the names"
)]
#[path = "../../crates/canoa/build/names.rs"]
mod names;

fn main() {
    let manifest = std::path::PathBuf::from(
        std::env::var_os("CARGO_MANIFEST_DIR").expect("cargo sets CARGO_MANIFEST_DIR"),
    );
    emit::env(&emit::read(&manifest.join("../../crates/canoa/brand/brand.json")).names);
    println!("cargo::rerun-if-changed=build.rs");
    if std::env::var("CARGO_CFG_TARGET_ENV").as_deref() == Ok("msvc") {
        // The linker asks for a definition file that marks the COM entry points private; that changes nothing in the DLL.
        println!("cargo::rustc-cdylib-link-arg=/IGNORE:4104");
        // Visual C++'s runtime library is linked in, as a computer may not have it; the C library (`ucrt`) is Windows' own.
        for arg in [
            "/NODEFAULTLIB:msvcrt.lib",
            "/NODEFAULTLIB:vcruntime.lib",
            "/NODEFAULTLIB:libucrt.lib",
            "/DEFAULTLIB:libcmt.lib",
            "/DEFAULTLIB:libvcruntime.lib",
            "/DEFAULTLIB:ucrt.lib",
        ] {
            println!("cargo::rustc-cdylib-link-arg={arg}");
        }
    }
}
