//! Exercise the manifest shipped with the protocol example on every checkout.
//! Include any sibling engine manifests in the same checks. Registration
//! probes a worker's schema when its executable is available.

use std::fs;
use std::path::PathBuf;

use typio_daemon::engine_loader::{EngineLoader, LoadError, SkipReason};

fn real_manifests() -> Vec<PathBuf> {
    let here = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let mut paths = vec![here.join("../typio-engine-protocol/examples/typio-engine-hello.toml")];
    let engines = here.join("../../../engines");
    for name in ["compose", "mozc", "rime", "sherpa"] {
        let dir = engines.join(format!("typio-engine-{name}"));
        let file = format!("typio-engine-{name}.toml");
        // Prefer a generated manifest over its source, as in a packaged build.
        if let Some(path) = [dir.join("build").join(&file), dir.join(file)]
            .into_iter()
            .find(|path| path.try_exists().expect("cannot inspect engine manifest"))
        {
            paths.push(path);
        }
    }
    paths
}

#[test]
fn all_real_manifests_parse_and_validate() {
    for path in real_manifests() {
        let manifest_name = path.display();
        let m = typio_daemon::engine_loader::manifest::EngineManifest::read_from(&path)
            .unwrap_or_else(|e| panic!("failed to parse real manifest {}: {e}", path.display()));
        assert!(
            m.has_required_fields(),
            "{manifest_name} is missing required fields"
        );
        assert_eq!(
            m.protocol, "typio-engine-protocol",
            "{manifest_name} declares unexpected protocol"
        );
        assert!(
            matches!(m.engine_type.as_str(), "keyboard" | "voice"),
            "{manifest_name} declares invalid type {:?}",
            m.engine_type
        );
        assert!(
            !m.effective_languages().is_empty(),
            "{manifest_name} declares no languages"
        );
    }
}

#[test]
fn all_real_manifests_register_into_typio_runtime() {
    let mut loader = EngineLoader::with_voice();
    let mut registry = typio_runtime::core::registry::EngineRegistry::new();
    for path in real_manifests() {
        let engine = loader
            .load_single(&mut registry, &path)
            .unwrap_or_else(|e| panic!("{}: load_single failed: {e}", path.display()));
        assert!(registry.find_index(&engine.name).is_some());
    }
    assert!(registry.list_keyboards().contains(&"hello"));
}

#[test]
fn duplicate_registration_of_same_engine_is_skipped_not_failed() {
    let mut loader = EngineLoader::with_voice();
    let mut registry = typio_runtime::core::registry::EngineRegistry::new();
    for manifest in real_manifests() {
        let engine = loader
            .load_single(&mut registry, &manifest)
            .expect("first load");
        match loader.load_single(&mut registry, &manifest) {
            Err(LoadError::Skipped(SkipReason::AlreadyRegistered(name))) => {
                assert_eq!(name, engine.name);
            }
            other => panic!("expected AlreadyRegistered skip, got {other:?}"),
        }
    }
}

/// A self-contained fixture: write a manifest into a temp dir at test time
/// (does not depend on sibling repos being built) and verify load_dir
/// produces the right LoadDirReport.
#[test]
fn fixture_load_dir_round_trip() {
    let temp = tempfile::tempdir().expect("tempdir");
    let dir = temp.path();

    fs::write(
        dir.join("typio-engine-fixture.toml"),
        r#"
name = "fixture"
type = "keyboard"
protocol = "typio-engine-protocol"
display_name = "Fixture"
description = "test fixture"
command = "/nonexistent/typio-engine-fixture"
args = []
required = ["preedit"]
languages = ["und"]
"#,
    )
    .unwrap();

    // Create the icons dir BEFORE writing into it.
    fs::create_dir_all(dir.join("icons")).unwrap();

    let mut loader = EngineLoader::new();
    let mut registry = typio_runtime::core::registry::EngineRegistry::new();
    let report = loader.load_dir(&mut registry, dir);

    assert_eq!(report.registered.len(), 1);
    assert!(report.skipped.is_empty());
    assert!(report.failed.is_empty());
    assert_eq!(registry.list_keyboards(), vec!["fixture"]);
    assert_eq!(
        loader.discovered_icon_theme_path(),
        Some(dir.join("icons").as_path())
    );
}
