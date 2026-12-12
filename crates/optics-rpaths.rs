// Shared by the Typio build scripts. Included with `include!` because it is
// ordinary build-script code, not a crate module.
//
// Cargo does not propagate a dependency build script's `rustc-link-arg` to a
// downstream binary or test harness, so the safe `optics-*` wrapper crates
// republish their dynamic library search paths through Cargo `links` metadata
// (`DEP_OPTICS_GFX_RS_RPATHS`, `DEP_OPTICS_TEXT_RS_RPATHS`,
// `DEP_OPTICS_APP_RS_RPATHS`). Relay those directories verbatim here: they are
// empty when Optics links statically and carry the exact non-system libdirs
// when Optics links dynamically.

/// Relay semicolon-separated `DEP_OPTICS_*_RS_RPATHS` metadata into linker
/// rpath arguments for the calling crate's binaries and test harnesses.
fn relay_optics_rpaths(dep_vars: &[&str]) {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_else(|_| "linux".to_string());
    if target_os == "windows" {
        return;
    }

    let mut dirs = Vec::new();
    for var in dep_vars {
        let Ok(raw) = std::env::var(var) else {
            continue;
        };
        for dir in raw.split(';').filter(|s| !s.is_empty()) {
            let dir = dir.to_owned();
            if !dirs.contains(&dir) {
                dirs.push(dir);
            }
        }
    }

    if dirs.is_empty() {
        return;
    }

    if target_os != "macos" {
        println!("cargo:rustc-link-arg=-Wl,--disable-new-dtags");
    }
    for dir in dirs {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
    }
}
