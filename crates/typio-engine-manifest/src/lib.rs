//! Typed contract for `typio-engine-*.toml` process manifests.
//!
//! The manifest is shared by discovery, conformance tooling, and engine
//! packages. It describes how to start an isolated, sandboxed engine process;
//! it does not expose an in-process implementation ABI.

use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Protocol identifier required in current engine manifests.
pub const ENGINE_PROTOCOL: &str = "typio-engine-protocol";

/// Default language code used when `languages` is empty.
pub const DEFAULT_LANGUAGE: &str = "und";

/// Parsed representation of a `typio-engine-*.toml` manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineManifest {
    /// Machine-readable engine identifier.
    pub name: String,
    /// Engine category: `keyboard` or `voice`.
    #[serde(rename = "type")]
    pub engine_type: String,
    /// Wire protocol spoken by the engine process.
    pub protocol: String,
    /// Binary to execute, optionally relative to the manifest directory.
    pub command: Option<String>,
    /// Human-readable name.
    pub display_name: Option<String>,
    /// Free-form description.
    pub description: Option<String>,
    /// Author attribution.
    pub author: Option<String>,
    /// Freedesktop icon name.
    pub icon: Option<String>,
    /// Ordered language list, primary first.
    #[serde(default)]
    pub languages: Vec<String>,
    /// Process arguments passed to `command`.
    #[serde(default)]
    pub args: Vec<String>,
    /// Capabilities that the host must provide.
    #[serde(default)]
    pub required: Vec<String>,
    /// Capabilities that the engine can use when available.
    #[serde(default)]
    pub optional: Vec<String>,
    /// Declarative least-privilege OS sandbox policy.
    #[serde(default)]
    pub sandbox: SandboxPolicy,
    /// Declarative external assets required or recommended by this engine.
    #[serde(default)]
    pub assets: HashMap<String, AssetSpec>,
}

/// Declarative least-privilege sandbox policy for an engine child process.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SandboxPolicy {
    /// Whether the engine is permitted to make or accept TCP network connections.
    /// Defaults to `false` (network-isolated).
    #[serde(default)]
    pub network: bool,
    /// Additional filesystem paths the engine may read, beyond standard system
    /// libraries and Typio-managed engine directories.
    #[serde(default)]
    pub read_paths: Vec<String>,
    /// Additional filesystem paths the engine may write, beyond its own
    /// Typio-managed data and state directories.
    #[serde(default)]
    pub write_paths: Vec<String>,
    /// Optional virtual address space ceiling in MiB (`RLIMIT_AS`).
    /// Leave unset for engines that reserve large mmap arenas (e.g. ONNX Runtime).
    #[serde(default)]
    pub max_memory_mb: Option<u64>,
}

/// Declarative external asset specification (e.g. models, dictionaries).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AssetSpec {
    /// Asset identifier.
    pub id: String,
    /// Human-readable description.
    pub description: Option<String>,
    /// Version tag.
    pub version: Option<String>,
    /// Download source URL.
    pub url: String,
    /// Optional SHA-256 integrity checksum.
    pub sha256: Option<String>,
    /// Target directory relative to the host data directory ($XDG_DATA_HOME/typio/).
    pub target_dir: String,
    /// Required file paths relative to target_dir.
    pub required_files: Vec<String>,
}

impl EngineManifest {
    /// Parse a manifest from TOML text.
    pub fn parse(toml_text: &str) -> Result<Self, toml::de::Error> {
        toml::from_str(toml_text)
    }

    /// Read and parse a manifest from disk.
    pub fn read_from(path: &Path) -> Result<Self, ManifestError> {
        let text = std::fs::read_to_string(path)
            .map_err(|error| ManifestError::Read(path.to_path_buf(), error))?;
        Self::parse(&text).map_err(|error| ManifestError::Parse(path.to_path_buf(), error))
    }

    /// Whether all required manifest fields are present and non-empty.
    pub fn has_required_fields(&self) -> bool {
        !self.name.is_empty()
            && !self.engine_type.is_empty()
            && !self.protocol.is_empty()
            && self
                .command
                .as_deref()
                .is_some_and(|value| !value.is_empty())
    }

    /// Resolve the engine command and arguments against the manifest path.
    pub fn argv(&self, manifest_path: &Path) -> Result<Vec<String>, ManifestError> {
        self.argv_with_search_dirs(manifest_path, &[])
    }

    /// Resolve the engine command and arguments against `manifest_path`,
    /// searching `search_dirs` (in order) when `command` is a bare executable
    /// name containing no path separator.
    pub fn argv_with_search_dirs(
        &self,
        manifest_path: &Path,
        search_dirs: &[&Path],
    ) -> Result<Vec<String>, ManifestError> {
        let command = self
            .command
            .as_deref()
            .filter(|value| !value.is_empty())
            .ok_or_else(|| ManifestError::MissingCommand(manifest_path.to_path_buf()))?;
        let mut argv = Vec::with_capacity(1 + self.args.len());
        argv.push(resolve_command_in(manifest_path, command, search_dirs));
        argv.extend(
            self.args
                .iter()
                .filter(|value| !value.is_empty())
                .map(|value| resolve_path_arg(manifest_path, value)),
        );
        Ok(argv)
    }

    /// Ordered language list with the default fallback applied when empty.
    pub fn effective_languages(&self) -> Vec<String> {
        if !self.languages.is_empty() {
            return self.languages.clone();
        }
        vec![DEFAULT_LANGUAGE.to_string()]
    }

    /// Primary language after applying the default fallback.
    pub fn primary_language(&self) -> String {
        self.effective_languages()
            .into_iter()
            .next()
            .unwrap_or_else(|| DEFAULT_LANGUAGE.to_string())
    }
}

/// Error reading or resolving an engine manifest.
#[derive(Debug)]
pub enum ManifestError {
    /// The manifest could not be read.
    Read(PathBuf, std::io::Error),
    /// The manifest was not valid TOML.
    Parse(PathBuf, toml::de::Error),
    /// The required command was absent or empty.
    MissingCommand(PathBuf),
}

impl std::fmt::Display for ManifestError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Read(path, error) => {
                write!(
                    formatter,
                    "cannot read manifest {}: {error}",
                    path.display()
                )
            }
            Self::Parse(path, error) => write!(
                formatter,
                "manifest {} is not valid TOML: {error}",
                path.display()
            ),
            Self::MissingCommand(path) => write!(
                formatter,
                "manifest {} is missing required `command` field",
                path.display()
            ),
        }
    }
}

impl std::error::Error for ManifestError {}

/// Resolve a command or argument using manifest-relative path semantics.
pub fn resolve_path_arg(manifest_path: &Path, value: &str) -> String {
    if value.is_empty() || value.starts_with('/') || !value.contains('/') {
        return value.to_string();
    }
    manifest_path
        .parent()
        .unwrap_or_else(|| Path::new(""))
        .join(value)
        .to_string_lossy()
        .into_owned()
}

/// Resolve an engine `command` against `manifest_path` and ordered `search_dirs`.
///
/// - Absolute paths and relative paths containing `/` follow manifest-relative
///   semantics via [`resolve_path_arg`].
/// - Bare executable names (no `/`) are probed across `search_dirs` in order;
///   the first existing executable file wins, otherwise the bare name is
///   returned intact for `$PATH` lookup.
pub fn resolve_command_in(manifest_path: &Path, command: &str, search_dirs: &[&Path]) -> String {
    if command.is_empty() || command.starts_with('/') || command.contains('/') {
        return resolve_path_arg(manifest_path, command);
    }
    for dir in search_dirs {
        let candidate = dir.join(command);
        if is_executable_file(&candidate) {
            return candidate.to_string_lossy().into_owned();
        }
    }
    command.to_string()
}

#[cfg(unix)]
fn is_executable_file(path: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    path.metadata()
        .is_ok_and(|meta| meta.is_file() && (meta.permissions().mode() & 0o111 != 0))
}

#[cfg(not(unix))]
fn is_executable_file(path: &Path) -> bool {
    path.is_file()
}

/// Whether a filename is a source engine manifest rather than an installed copy.
pub fn is_manifest_filename(name: &str) -> bool {
    name.starts_with("typio-engine-")
        && name.ends_with(".toml")
        && !name.ends_with(".installed.toml")
}

#[cfg(test)]
mod tests {
    use super::*;

    const SAMPLE: &str = r#"
name = "rime"
type = "keyboard"
protocol = "typio-engine-protocol"
display_name = "Rime"
icon = "typio-rime-symbolic"
languages = ["zh", "yue"]
command = "./typio-engine-rime"
args = ["--user-data", "./data"]
required = ["preedit", "candidates"]
optional = ["prediction"]

[sandbox]
network = false
read_paths = ["/usr/share/rime-data"]
write_paths = ["~/.local/share/fcitx5/rime"]
"#;

    #[test]
    fn parses_and_resolves_complete_manifest() {
        let manifest = EngineManifest::parse(SAMPLE).unwrap();
        assert!(manifest.has_required_fields());
        assert_eq!(manifest.effective_languages(), vec!["zh", "yue"]);
        assert_eq!(manifest.primary_language(), "zh");
        assert!(!manifest.sandbox.network);
        assert_eq!(manifest.sandbox.read_paths, vec!["/usr/share/rime-data"]);
        assert_eq!(
            manifest.sandbox.write_paths,
            vec!["~/.local/share/fcitx5/rime"]
        );
        assert_eq!(
            manifest
                .argv(Path::new("/etc/typio/engines/typio-engine-rime.toml"))
                .unwrap(),
            vec![
                "/etc/typio/engines/./typio-engine-rime",
                "--user-data",
                "/etc/typio/engines/./data",
            ]
        );
    }

    #[test]
    fn rejects_legacy_language_and_arg_fields() {
        assert!(
            EngineManifest::parse(
                r#"
name = "x"
type = "keyboard"
protocol = "typio-engine-protocol"
command = "x"
language = "zh"
"#,
            )
            .is_err()
        );
        assert!(
            EngineManifest::parse(
                r#"
name = "x"
type = "keyboard"
protocol = "typio-engine-protocol"
command = "x"
arg = "--first"
"#,
            )
            .is_err()
        );
    }

    #[test]
    fn language_fallback_and_filename_filter_are_stable() {
        let mut manifest = EngineManifest::parse(SAMPLE).unwrap();
        manifest.languages.clear();
        assert_eq!(manifest.effective_languages(), vec![DEFAULT_LANGUAGE]);
        assert!(is_manifest_filename("typio-engine-rime.toml"));
        assert!(!is_manifest_filename("typio-engine-rime.installed.toml"));
    }

    #[test]
    fn parses_declarative_assets_table() {
        let text = r#"
name = "sherpa-onnx"
type = "voice"
protocol = "typio-engine-protocol"
command = "sherpa"

[assets.model]
id = "sensevoice-small-int8"
description = "SenseVoice Small int8 model"
version = "2024-07-17"
url = "https://example.com/model.tar.bz2"
sha256 = "7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e"
target_dir = "sherpa-onnx/sensevoice"
required_files = ["model.int8.onnx", "tokens.txt"]
"#;
        let manifest = EngineManifest::parse(text).unwrap();
        let spec = manifest.assets.get("model").expect("model asset present");
        assert_eq!(spec.id, "sensevoice-small-int8");
        assert_eq!(spec.required_files, vec!["model.int8.onnx", "tokens.txt"]);
        assert_eq!(
            spec.sha256.as_deref(),
            Some("7d1efa2138a65b0b488df37f8b89e3d91a60676e416f515b952358d83dfd347e")
        );
    }

    #[test]
    fn resolves_bare_command_from_search_dirs_in_order() {
        #[cfg(unix)]
        use std::os::unix::fs::PermissionsExt;

        let root = std::env::temp_dir().join(format!(
            "typio-manifest-resolve-test-{}",
            std::process::id()
        ));
        let first = root.join("first");
        let second = root.join("second");
        std::fs::create_dir_all(&first).unwrap();
        std::fs::create_dir_all(&second).unwrap();

        // A non-executable file in `first` must be skipped in favor of an
        // executable in `second`.
        let non_exec = first.join("typio-engine-mozc");
        std::fs::write(&non_exec, b"not executable").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o644)).unwrap();

        let in_second = second.join("typio-engine-mozc");
        std::fs::write(&in_second, b"stub").unwrap();
        #[cfg(unix)]
        std::fs::set_permissions(&in_second, std::fs::Permissions::from_mode(0o755)).unwrap();

        let manifest = EngineManifest::parse(
            r#"
name = "mozc"
type = "keyboard"
protocol = "typio-engine-protocol"
command = "typio-engine-mozc"
"#,
        )
        .unwrap();

        let argv = manifest
            .argv_with_search_dirs(
                Path::new("/usr/share/typio/engines/typio-engine-mozc.toml"),
                &[first.as_path(), second.as_path()],
            )
            .unwrap();
        assert_eq!(argv, vec![in_second.to_string_lossy().into_owned()]);

        // Once executable, the first matching directory wins.
        #[cfg(unix)]
        std::fs::set_permissions(&non_exec, std::fs::Permissions::from_mode(0o755)).unwrap();
        let argv = manifest
            .argv_with_search_dirs(
                Path::new("/usr/share/typio/engines/typio-engine-mozc.toml"),
                &[first.as_path(), second.as_path()],
            )
            .unwrap();
        assert_eq!(argv, vec![non_exec.to_string_lossy().into_owned()]);

        // Missing binary falls back to bare name for $PATH resolution.
        let argv = manifest
            .argv_with_search_dirs(
                Path::new("/usr/share/typio/engines/typio-engine-mozc.toml"),
                &[root.join("missing").as_path()],
            )
            .unwrap();
        assert_eq!(argv, vec!["typio-engine-mozc"]);

        let _ = std::fs::remove_dir_all(&root);
    }
}
