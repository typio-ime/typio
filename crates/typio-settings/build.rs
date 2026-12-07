//! Build script for typio-settings.
//!
//! The settings application depends on `optics-app`, so it does not see the
//! transitive `-sys` crates' `links` metadata directly.
//! Re-emit the native library rpaths when Optics is linked dynamically so local
//! and CI binaries load the sibling Optics build tree rather than a stale
//! system install. Statically linked binaries emit no rpath tags.

include!("../optics-rpaths.rs");

fn main() {
    emit_optics_rpaths();
    rerun_on_optics_paths();
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=../optics-rpaths.rs");
}
