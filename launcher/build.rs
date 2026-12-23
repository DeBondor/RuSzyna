// SPDX-License-Identifier: MPL-2.0
//! Gives the main thread of the launcher more room: GPUI lays the whole window out there by functions which call each other,
//! and Windows gives a program 1 MB unless it asks for more.

fn main() {
    println!("cargo:rerun-if-changed=build.rs");
    let of = |name: &str| std::env::var(name).unwrap_or_default();
    if of("CARGO_CFG_TARGET_OS") == "windows" {
        let wish = if of("CARGO_CFG_TARGET_ENV") == "msvc" {
            "/STACK:8388608"
        } else {
            "-Wl,--stack,8388608"
        };
        println!("cargo:rustc-link-arg-bins={wish}");
    }
}
