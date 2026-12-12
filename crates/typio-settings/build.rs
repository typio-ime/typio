//! Build script for typio-settings.
//!
//! Relays the rpath metadata published by `optics-app` (`links = "optics_app_rs"`)
//! into linker arguments so dynamically linked binaries load the same Optics
//! shared libraries that bindgen saw. Statically linked binaries receive an
//! empty metadata list and emit no rpath tags.

include!("../optics-rpaths.rs");

fn main() {
    relay_optics_rpaths(&["DEP_OPTICS_APP_RS_RPATHS"]);
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../optics-rpaths.rs");
}
