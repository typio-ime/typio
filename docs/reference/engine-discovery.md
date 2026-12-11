# Engine Discovery Reference

## Search Path

| Order | Source | Path |
|---|---|---|
| 1 | `-E` / `--engine-dir DIR` | Directories given on the command line; repeatable; scanned in the order given |
| 2 | `$TYPIO_ENGINE_PATH` | Colon-separated directory list; scanned in listed order |
| 3 | System engine dir | Compile-time `<prefix>/<datadir>/typio/engines` |

| Rule | Value |
|---|---|
| Duplicate names | First registered engine wins; later duplicates are rejected |
| Missing directory | Ignored |
| User auto-scan | None |
| Decision record | [ADR-0029](../adr/0029-engine-package-install-layout.md) |

## Manifest Files

| Rule | Value |
|---|---|
| Required prefix | `typio-engine-` |
| Required suffix | `.toml` |
| Loaded example | `typio-engine-rime.toml` |
| Ignored | Files not matching `typio-engine-*.toml` |

## Manifest Keys

| Key | Required | Repeatable | Value |
|---|---:|---:|---|
| `name` | Yes | No | Engine identifier used by config, the command-line interface, and `typioctl` |
| `type` | Yes | No | `keyboard` or `voice` |
| `protocol` | Yes | No | `typio-engine-protocol` |
| `command` | Yes | No | Engine executable; values containing `/` resolve relative to the manifest file, while bare names (e.g. `typio-engine-mozc`) resolve against `<libexecdir>/typio/engines/` (and local `target/{release,debug}` for non-system dev directories) before falling back to `$PATH` |
| `args` | No | No | Engine argv array; values containing `/` resolve relative to the manifest file |
| `display_name` | No | No | Human-readable name |
| `description` | No | No | Short description |
| `author` | No | No | Engine author or vendor |
| `icon` | No | No | Freedesktop icon name |
| `language` | No | No | [BCP 47](https://www.rfc-editor.org/info/bcp47) language tag ([format spec](configuration.md)); default `und`; superseded by `languages` ([ADR-0031](../adr/0031-language-first-switching-surface.md)) |
| `languages` | No | No | TOML array of [BCP 47](https://www.rfc-editor.org/info/bcp47) tags ([format spec](configuration.md)), ordered, primary first; `"mul"` declares every language; wins over `language` when both are present |
| `required` | No | No | Required capability array |
| `optional` | No | No | Optional capability array |

## Engine Protocol

| Item | Value |
|---|---|
| Protocol | Typio Engine Protocol |
| Manifest value | `protocol = "typio-engine-protocol"` |
| Transport | Private fd 3 channel passed to the engine process |
| Maximum frame payload | 8 MiB |
| EngineHello / HostHello handshake timeout | 5 seconds |
| Key and availability timeout | 100 milliseconds |
| Initialization timeout | 60 seconds |
| Config-reload and command-invoke timeout | 5 seconds |
| Voice `process-audio` timeout | 120 seconds |
| Other request timeout | 500 milliseconds |
| Standard output | Logs only |
| Standard error | Logs only |
| Host registration | Typed `EngineRegistry` process backend |
| Engine process model | One executable per engine package |
| Installed executable location | `<prefix>/<libexecdir>/typio/engines/` |
| Installed manifest location | `<prefix>/<datadir>/typio/engines/` |

## Capabilities

| Capability | Host support |
|---|---|
| `preedit` | Yes |
| `candidates` | Yes |
| `prediction` | Yes |
| `punctuation` | Yes |
| `learning` | Yes |
| `voice_input` | Voice builds only |
| `continuous_voice` | Voice builds only |

## Bundled Icons

| Item | Value |
|---|---|
| Location | `<engine-dir>/icons/` |
| Layout | Freedesktop hicolor icon-theme layout |
| Effect | Directory is added to the tray `IconThemePath` |

## Related

- [How to Package for Distribution](../how-to/package-for-distribution.md)
- [Troubleshooting](../how-to/troubleshooting.md)
- [Engine Protocol](engine-protocol.md) — the manifest-declared worker contract
