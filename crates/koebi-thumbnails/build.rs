//! Linker settings of `koebi_thumbnails.dll`.
//!
//! The MSVC linker warns (LNK4104) that `DllGetClassObject` and `DllCanUnloadNow` should be
//! exported `PRIVATE`, out of the import library: COM servers' exports are found by
//! `GetProcAddress`, never linked against. Rust lists its exports without that keyword, and the
//! warning says nothing else, so it is ignored for this DLL alone; every other linker message
//! still fails the build.

fn main() {
    println!("cargo::rerun-if-changed=build.rs");
    let windows = std::env::var("CARGO_CFG_TARGET_OS").is_ok_and(|os| os == "windows");
    let msvc = std::env::var("CARGO_CFG_TARGET_ENV").is_ok_and(|target_env| target_env == "msvc");
    if windows && msvc {
        println!("cargo::rustc-cdylib-link-arg=/IGNORE:4104");
    }
}
