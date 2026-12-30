# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Fixed

- Discard unfinished composition when an editor deactivates and a new editor
  activates in separate Wayland batches during one event-loop iteration.
  Keep the keyboard grab and keymap available to the new editor.

## [0.6.14] - 2026-12-15

### Changed

- **Retire layout-only languages and `languages.<tag>.keyboard = "none"` (ADR-0068)**: every activatable language now requires a registered keyboard engine; unbacked tags in `languages.enabled` are filtered out and omitted from the tray menu, while zero-engine setups stay passive without grabbing the keyboard.
- **Release-triggered switch chord & pass-through output flushing**: handle `shortcuts.switch_language` on key release with proper composition/candidate cleanup, suppress firing and trailing switch-chord modifier releases from reaching engines, and drain/flush engine output before forwarding unconsumed keys.
- **Focus voice engine defaults on `sherpa-onnx`**: remove `typio-engine-whisper` from the sibling manifest loader smoke tests, config examples, and documentation in favor of `typio-engine-sherpa`.

## [0.6.13] - 2026-12-12

### Changed

- Resolve packaged worker names from libexec and development builds from Cargo output directories. Stage files with explicit permissions.
- Use Optics v0.0.106 for the panel, tray icons and Settings. Check every Settings page for overflow and duplicate widget IDs.
- Share worker launch, frame deadlines and handshake rules between the daemon and conformance checker. Add isolated model and speech fixtures with `--model-dir` and `--audio-f32`.
- Update serde_json, event-listener, rustix and Tokio to patched releases. Replace yanked async-executor and pin-project-lite versions.

## [0.6.12] - 2026-12-07

### Changed

- **Engine Protocol v2 binary wire codec.** Upgraded `typio-engine-protocol` to
  protocol major version 2 with a zero-dependency binary codec and updated the
  runtime backend, conformance runner (`typio-engine-check`), and example worker
  to speak v2 frames.
- **Strict engine manifest schema.** `typio-engine-manifest` now enforces
  `#[serde(deny_unknown_fields)]`, removes legacy singular `language` and `arg`
  fields, and adds declarative `[sandbox]` policy support.
- **Modularized process backend.** Split `typio-runtime`'s engine process
  backend into dedicated `transport`, `convert`, and `sandbox` modules.
- **Sibling engine workspace path.** Updated engine loader test paths and
  developer docs from `../typio-engines` to `../engines`.

### Added

- **Least-privilege Linux OS sandboxing for engine workers.** Engine worker
  processes now apply `PR_SET_NO_NEW_PRIVS`, `RLIMIT_CORE = 0`, optional
  `RLIMIT_AS` (`[sandbox].max_memory_mb`), and Linux Landlock filesystem and
  network restrictions directly in `pre_exec` based on the manifest's
  `[sandbox]` declaration.

## [0.6.11] - 2026-12-07

### Changed

- **Optics v0.0.101 alignment.** Replaced the retired `optics` facade with
  direct `optics-gfx`, `optics-text`, and `optics-app` workspace dependencies
  at tag `v0.0.101` (each with `features = ["static"]`), and moved CI
  `OPTICS_PINNED_REF` to `a5c523da`. Dropped the removed `svg` layer from the
  rpath probe and CI link gate, adopted per-corner rrect radii in the Panel,
  replaced `Config::inspector()` with `Config::devtools(DevtoolsMode::Env)`,
  and moved the settings UI onto the builder, `Nav`, `ToastQueue`, and badge
  APIs, with sidebar selection replacing the nav entry instead of pushing an
  unreachable history. Amended `[INV-WKS-06]` (ADR-0067).
- **CI provisions the Optics toolchain once.** A composite action,
  `.github/actions/build-optics`, installs Meson 1.8+, `clang-19` (C23
  `#embed`), `spirv-tools`, FriBidi, `libsystemd`, and a SHA-256-verified Slang
  release, replacing three duplicated steps that used distribution Meson 1.3,
  GCC 13, and the no-longer-used `glslang-tools`.
- **Developer and packaging docs list the current Optics build toolchain**
  (Meson 1.8+, GCC 15+/Clang 19+, `slangc`, `spirv-val`) and the promotion guide
  updates all three Optics tags and CI's pin.

### Added

- **`scripts/check-optics-pin.sh`**, run first in CI, fails when the Optics
  tags in `Cargo.toml` disagree or `OPTICS_PINNED_REF` is not the commit the
  tag resolves to.
- **A Documentation governance CI job** running `tools/check-docs.sh`, which
  the testing guide already listed as a blocking gate.

### Fixed

- **Held-key replay after a single press.** A release now reaches the
  application the moment it is dequeued, before the host or engine routes it.
  Previously it waited behind the engine's `process-key` round trip, so an engine
  stall stretched the hold the application observed past its repeat delay and it
  typed the key again. Wireless keyboards were hit hardest because their radio
  latency already uses up most of that delay.
- **Engine stalls no longer block the key path on reaping.** A worker poisoned
  by a missed key deadline is now only sent `SIGKILL` on the main thread. It is
  reaped on a detached thread, before its replacement is spawned. Previously the
  main loop waited for the worker to exit, which took 200 ms–1 s while the
  worker was in uninterruptible I/O.
- **Engines get to flush on shutdown.** The host sent `Shutdown` and then
  killed the worker at once, so Rime's `RimeFinalize` never ran when switching
  engines, stopping an idle engine, or exiting, and recently learned words
  could be lost. A healthy worker now gets up to 2 s to exit by itself before
  it is killed, off the main thread. The daemon waits for that before it exits.
- **One worker process per engine.** A replacement worker starts only after
  its predecessor has been reaped, including when the engine is re-activated
  while a respawn is in flight or reloaded over TIP, so two Rime processes
  never compete for the user-dictionary lock.
- **Voice inference no longer stalls the main loop.** Checking whether a worker
  was poisoned took the transport lock, which a voice inference holds for up to
  120 s. The flag is now atomic.
- **Failed engine respawns are retried.** A respawn that failed left the backend
  without a worker until the engine was switched by hand, because the retry was
  gated on a worker that no longer existed. The retry now fires once its backoff
  expires, and a respawn thread that cannot start or dies counts as a failure
  instead of panicking or being silently forgotten.
- **The Valgrind leak gate can fail.** Each run was piped through
  `grep … || true`, which discarded Valgrind's `--error-exitcode`, so a definite
  leak never failed the job. Exit statuses are now checked per run, and test
  executables are resolved from Cargo's JSON output instead of the newest file
  in `target/debug/deps`.

## [0.6.10] - 2026-11-25

### Changed

- **Optics v0.0.86 alignment and dual-mode dev workflow.** Bumped the `optics`
  facade pin in `Cargo.toml` and `OPTICS_PINNED_REF` in CI to `v0.0.86`
  (`d84a8b33`), keeping `features = ["static"]` on canonical/production builds
  while switching `.cargo/optics-local.toml` to `OPTICS_DYNAMIC = "1"` for fast
  shared-library iteration in linked dev worktrees (with `OPTICS_DYNAMIC=0`
  disabling the override on demand). Renamed the contributor guide to
  `docs/dev/optics-local-development.md` and strengthened CI's static-link gate
  to verify zero `liboptics_*.so` `NEEDED` entries and zero `RPATH`/`RUNPATH`
  tags on `typio` and `typio-settings`.
- **Build script cleanup.** Removed obsolete in-tree `optics/` Meson auto-build
  blocks from `typio-daemon` and `typio-host-platform` build scripts and
  deduplicated `typio-settings`'s rpath emission onto `crates/optics-rpaths.rs`.

### Fixed

- **Safe `xtask` installation and uninstallation.** Fixed `cargo xtask uninstall`
  so it removes only Typio-installed icon files (pruning empty parent
  directories) instead of deleting the shared `share/icons/hicolor` directory,
  properly removes the rendered `typio.service` unit, supports `--destdir`, and
  fails fast in `install` before mutating the destination tree when required
  build artifacts are missing.

## [0.6.9] - 2026-11-23

### Changed

- **Optics v0.0.83 explicit static linking.** Moved the `optics` facade pin and
  CI `OPTICS_PINNED_REF` to `v0.0.83` and enabled its new `static` feature on
  the workspace dependency. Optics's default Rust link mode is now
  shared-preferred, so declaring `static` keeps the self-contained release
  binaries from ADR-0064/ADR-0065 instead of silently acquiring a
  `liboptics_*.so` runtime dependency. `OPTICS_STATIC=1` remains an equivalent
  override and `OPTICS_DYNAMIC=1` still selects the shared build; the
  conditional rpath emission and release `-O0` gfx guard are unchanged.
  Recorded in ADR-0066.
- **Tray registration no longer blocks daemon startup.** The tray's session-bus
  connection now bounds every method round-trip (one second), so a
  StatusNotifierWatcher that accepts `RegisterStatusNotifierItem` and never
  replies can no longer stall `App::init` before the daemon binds its UDS
  socket and connects to Wayland. The tray degrades to unregistered with a
  warning instead.
- **Optics v0.0.82 semantic module alignment.** Moved the `optics` facade pin
  and CI `OPTICS_PINNED_REF` to `v0.0.82` and adopted Optics's semantic module
  names (Optics ADR-0170/ADR-0172). The daemon and host platform now enable the
  `text` facade feature and reach raw FFI through `optics::gfx::sys` and
  `optics::text::sys`; canvas and text entry points follow the zero-stutter
  `optics_gfx_*` / `optics_text_*` symbols (for example
  `optics_gfx_canvas_create`, `optics_text_measure`). Native discovery maps the
  `libs/<module>` subdirectories to `liboptics_<module>` stems and accepts
  `OPTICS_<MODULE>_BUILD_DIR`, and the managed Meson setup passes `-Dtext=true`.
  Typio's own vocabulary follows: `FluxPanel` is now `Panel` and the generated
  `HAVE_FLUX` constant is `HAVE_OPTICS_GFX`. Static Optics bundling and the
  release `-O0` gfx guard are unchanged. Recorded in ADR-0065.
- **Optics v0.0.81 alignment and static Optics bundling.** Moved the `optics`
  facade pin and CI `OPTICS_PINNED_REF` to `v0.0.81`, updated the local patch
  path in `.cargo/optics-local.toml` to `../optics/crates/optics` (Optics
  ADR-0169), and adopted Optics's unified `OPTICS_BUILD_DIR` /
  `OPTICS_SOURCE_DIR` environment overrides with `OPTICS_STATIC=1` so Typio
  bundles Optics archives statically by default. Typio build scripts now emit
  build-tree rpaths (and `--disable-new-dtags` in `typio-settings`) only when
  Optics is linked dynamically (`OPTICS_DYNAMIC=1` or shared-only trees), so
  statically linked `typio` and `typio-settings` binaries carry no Optics
  `DT_NEEDED` or build-tree rpath entries while release builds still reject
  unoptimized `-O0` Flux trees (ADR-0064).
- **Removed unused workspace dependencies.** Dropped the unused leaf-binary
  entries (`typio-control`, `typio-daemon`, `typio-engine-check`) from
  `[workspace.dependencies]` in `Cargo.toml` to eliminate Cargo manifest
  warnings.

## [0.6.8] - 2026-11-16

### Changed

- **Optics v0.0.80 alignment.** Moved the `optics` facade pin and CI
  `OPTICS_PINNED_REF` to the `v0.0.80` release. The daemon and host platform
  keep the `typography` feature; `typio-settings` moves from `platform` to
  `app`, because Iris no longer owns the application entry point and the new
  Aperture shell provides `Application`, `Config`, and `RunError` (ADR-0063).
- **CPU canvases use the unified Flux factory.** Panel and tray-badge canvases
  now pass a `flux_canvas_desc` with `FLUX_CANVAS_BACKEND_CPU` to
  `flux_canvas_create`; the retired `flux_canvas_create_cpu*` factories and
  supersampling options are gone. The Panel still renders entirely on the CPU
  into `wl_shm`, clears its whole retained framebuffer each pass, and creates
  no GPU object (ADR-0063, `[INV-PANEL-13]`).
- **Glyph and canvas operations use single descriptors.** Text measurement and
  drawing pass `glyph_measure_opts` and `glyph_draw_opts`; tray-badge outlines
  move into `glyph_draw_opts.outline_color` / `outline_width`, replacing the
  removed `glyph_draw_outlined` entry point. Panel fills wrap the existing
  geometry and brush in `flux_canvas_draw_geometry_opts` (ADR-0063).
- **Native rpath derivation includes Aperture.** The shared build helper and
  `.cargo/optics-local.toml` add `APERTURE_BUILD_DIR`,
  `APERTURE_SOURCE_DIR`, and `libs/aperture`, so `typio-settings` links and runs
  against the sibling Meson tree without `LD_LIBRARY_PATH` (ADR-0063).
- **Panel corner-antialiasing test locates the arc.** With v0.0.80's 1×
  analytic CPU coverage, the test scans the rounded corner for partial pixels
  instead of assuming a legacy edge pixel.

## [0.6.7] - 2026-11-12

### Changed

- **Optics v0.0.79 alignment and facade adoption.** Replaced the five granular
  workspace pins (`flux-sys`, `glyph-sys`, `iris`, `iris-sys`, `lens-sys`) with
  the single `optics` facade crate at `v0.0.79`, using
  `default-features = false` and per-crate features (`typography` for the
  daemon and host platform, `platform` for settings). Raw FFI now goes through
  the facade's `canvas::sys` / `typography::sys` re-exports. CI
  `OPTICS_PINNED_REF`, the local patch template, and the release-ref validator
  move atomically (ADR-0062).
- **Native rpaths are derived from the Optics build-tree variables.** The
  daemon, host-platform, and settings build scripts no longer depend on the
  `-sys` crates' now-transitive `links` metadata; they locate
  `libs/{flux,glyph,lens,iris,reticle}` under `FLUX_BUILD_DIR`,
  `GLYPH_BUILD_DIR`, `LENS_BUILD_DIR`, and `IRIS_BUILD_DIR` and emit the same
  rpaths directly (ADR-0062).
- **Local Optics development patches only the facade.** The
  `.cargo/optics-local.toml` template redirects
  `../optics/bindings/crates/optics`; its path dependencies resolve the unified
  bindings workspace, replacing the retired `bindings/*-rs` paths. The C
  umbrella, Reticle, Transit, Prism, and Vista designs remain declined because
  no Typio path reaches them (ADR-0062).

## [0.6.6] - 2026-11-12

### Changed

- **Optics v0.0.78 alignment.** Moved the five workspace dependency pins
  (`flux-sys`, `glyph-sys`, `iris`, `iris-sys`, `lens-sys`) and CI
  `OPTICS_PINNED_REF` from `v0.0.66` to `v0.0.78` as one atomic unit; the
  canonical `Cargo.lock` is regenerated when the change is promoted to `main`
  (ADR-0061).
- **Settings adopt the record-only Iris host-canvas contract.** `typio-settings`
  now calls `Application::run(config, build)` without the removed `PaintHost`
  argument. The application remains pure Lens chrome and does not register a
  host canvas callback.
- **Panel states its whole-extent clear explicitly.** `begin_panel_pass` sets
  `clear_extent: true` alongside the transparent clear, and the present helper
  documents that it uses `wl_surface.damage_buffer` (buffer-local pixels), not
  `wl_surface.damage`. The Panel keeps full-frame repaint and non-blocking
  `wl_shm` back-pressure; regional damage remains declined under ADR-0061.

## [0.6.5] - 2026-11-01

### Changed

- **Optics v0.0.66 alignment.** Moved the five workspace dependency pins
  (`flux-sys`, `glyph-sys`, `iris`, `iris-sys`, `lens-sys`) and CI
  `OPTICS_PINNED_REF` from `v0.0.62` to `v0.0.66` as one atomic unit (ADR-0058).
- **Settings textfield Return submission.** Adopted `Frame::textfield_ex` and
  `Response.submitted` in `typio-settings` so that pressing Return inside a
  configuration text field applies the value immediately without requiring an
  explicit mouse click on "Apply".
- **Documentation standards modernization.** Decoupled from external `docgov`
  tooling and eliminated the nested `docs/governance/` mirror. Established a
  flat native engineering standards suite directly in `docs/dev/standards/`,
  streamlined `AGENTS.md`, and updated `tools/check-docs.sh` for repository
  invariants and link integrity (ADR-0058).
- **Voice engine working set reclamation and idle eviction architecture.** Established
  engine-owned idle working set eviction for heavyweight speech recognition models
  (`idle_timeout_seconds`, defaulting to 1800s / 30m; 0 disables). Voice engines
  unload neural weights while remaining resident and listening on the Engine Protocol
  socket, reclaiming ~350 MB RSS after inactivity while maintaining zero-latency
  subsequent dictation bursts. Reinforced `typio-runtime` voice slot snapshots with
  automatic backend re-instantiation resilience (ADR-0059).
- **Engine task invocation syntax.** Replaced `typioctl engine do <name> <command>`
  and `typioctl engine setup [name]` with the target:action task syntax
  `typioctl engine <engine>:<action>` (e.g. `rime:deploy`, `sherpa-onnx:setup`).
  This cleanly decouples engine-owned tasks from generic host lifecycle commands
  and eliminates ambiguous verbs and host-level special casing (ADR-0057).
- **Declarative asset manifests and out-of-band engine provisioning.** Adopted
  out-of-band provisioning via `typioctl engine <engine>:setup` with interactive
  streaming progress and SHA-256 verification, while engine workers remain strictly
  offline zero-network runtimes scanning multi-tier XDG paths (ADR-0060).

## [0.6.4] - 2026-10-29

### Changed

- **Optics v0.0.62 alignment.** Moved the workspace pin and CI
  `OPTICS_PINNED_REF` from `v0.0.52` to `v0.0.62` as one atomic unit, since the
  `-sys` build scripts floor `pkg-config` far below the pin and would otherwise
  link a stale system install silently.
- **Tray badge outlines use `glyph_draw_outlined`.** Replaced nine hand-rolled
  `glyph_draw` calls — eight black offset copies plus the foreground — with the
  single upstream call, which dilates over eight *normalised* directions before
  the foreground pass. A two-glyph badge now builds its text layout once instead
  of nine times per size, and the outline keeps the requested contour radius
  instead of widening by √2 at the corners. Delivered ink coverage is unchanged.

### Fixed

- **Panel corners stay rounded after the candidate row shrinks.** The CPU pass
  was opened with `flux_canvas_begin(canvas, NULL)`, which *loads* the existing
  framebuffer instead of clearing it, and `ensure_canvas` keeps one canvas alive
  across resizes. Because the opaque panel body is drawn over `content_w - 2`
  logical px inside a usually-wider retained framebuffer, the previous frame's
  pixels survived outside the new body — and its 8 px corner arcs blended over
  the new body's corners. The panel therefore read as square on the right once
  the buffer had ever been wider than the current content, and kept vertical
  remnants at the bottom once it got shorter. The pass now clears to transparent,
  so the corner arcs reach the compositor and drag only the body. Covered by
  `shrinking_panel_keeps_rounded_corners`, which drives a wide frame then a
  narrow one through the same canvas and asserts all four corners are
  transparent and no pixel leaks past the body.
- **Removed three unenforced-safety escape hatches** in the same path, each of
  which had been suppressing a check that would have caught a real mistake:
  `flux_result_is_ok` was generic over `T` and recovered the discriminant with
  `transmute_copy`, silently reinterpreting the first four bytes of whatever it
  was handed — it is now typed to `flux_result`; `TextRaster`'s `unsafe impl
  Send` promised single-thread use that nothing enforced and nothing needed, so
  it is gone and the compiler now enforces the invariant; and
  `viewport_mapping_changed`'s eight positional `u32`/`i32` arguments, which made
  a swapped pair invisible, became a `ViewportMapping` value compared with
  `differs_from`.

- **The engine conformance probe now asserts substance.** `process_audio` sent an
  empty payload and accepted any reply containing a `TEXT` record, so an engine
  returning `Text("")` for every input passed. Measured on the shipped
  `typio-engine-sherpa` 0.3.0 stub: `Availability::Ready`, 1.5 s of audio at peak
  0.60, reply `Text("")`, and the gate reported 4 passed / 0 failed. The probe now
  sends 1.5 s of generated 440 Hz audio and requires a **non-empty** transcript
  from any engine that declares `voice_input`; `Text("")`, silence, and a bare
  `Ok` are failures. An engine that does not declare the capability must still
  answer with non-empty text or an explicit error. See ADR-0055.

- **Recording engines honour `engines.<name>.*` from `core.toml`.** The engine
  read neither of its two documented keys: `Engine` carried unused `model_setting`
  and `language` fields that nothing ever assigned, so `engines.sherpa-onnx.model`
  and `.language` were accepted, displayed, and ignored. It now reads
  `core.toml` at startup and on `ReloadConfig`. A wrong-typed value is reported
  rather than silently falling back to auto-detection.
- **`reload_active_config` covers the voice slot.** It iterated only
  `active_keyboard`, so a changed model or language never reached a running voice
  engine — and `ProcessBackend::on_config_change` deliberately defers voice to
  this path, so there was no second route. Both slots are now reloaded.
- **Engine conformance probe asserts substance, not presence.** See below.
- **The mock engine can observe `reload_config`.** Its inability to do so is why
  the voice-reload gap survived; `reload_active_config_reaches_both_keyboard_and_voice`
  now fails if either slot is skipped.

- **`[shortcuts]` is now enforced.** Every documented shortcut key is resolved
  from `core.toml`, matched on the keystroke path, and re-resolved on reload. The
  push-to-talk chord was hardcoded as `Super+V`; it now comes from
  `shortcuts.voice_ptt`, so a user whose compositor owns that chord can rebind it.
  `shortcuts.exit` (`Ctrl+Shift+Escape`) and `shortcuts.summon_indicator`
  (`Ctrl+Super+i`) had **no handler at all** — `KEY_ESCAPE` was defined and
  referenced nowhere — and now work.
- **New binding grammar and parser.** `crates/typio-host-types/src/key_binding.rs`
  parses `Ctrl+Alt+space`-style strings with case-insensitive modifiers, spacing
  tolerance, named keys (`space`…`f12`), modifier-only chords, and
  `none`/`disabled` for unbound. Matching is exact on the modifier set, so
  `Ctrl+Super+v` does not fire a `Super+v` binding.
- **A malformed binding is reported, never silently defaulted.** The daemon logs
  `shortcut binding rejected` with the key, value, and reason, and leaves that
  shortcut unbound — so "I rebound it and nothing happened" is visible instead of
  silent.
- **Defaults have one home.** `Shortcut::default_text` is read by the config
  schema, and a test asserts those defaults still match the reference page.
- **Deleted the dead legacy matching path**: `is_voice_ptt_key`, the hardcoded
  `V`/`SUPER`/not-`CTRL`/not-`ALT` predicate, `ShortcutBinding`, and the unused
  `KEY_ESCAPE`/`KEY_V`/`KEY_CAPITAL_V` constants on the policy path.
- **27 new tests**, including four that drive the real router with a rebound chord
  and assert both halves — the new binding fires and the old one stops. Verified
  by reverting to the hardcoded match: the test fails with
  `Super+V must not fire once the binding is rebound`.

### Documentation

- **ADR-0056 is Accepted.** It records that shortcut configuration is enforced
  rather than decorative; `switch_keyboard_engine` remains resolved-and-matched
  with no cycle action, recorded as a known gap. Every
  documented shortcut key is parsed, persisted, and displayed, but the frontend
  consults none of them: the push-to-talk chord is hardcoded as `Super+V` and
  `KEY_ESCAPE` is defined and unused. Recorded as **Proposed** with the
  enforcement contract, because the fix spans the router, the input driver, and
  the settings UI.
- **ADR-0054 and ADR-0055 record the engine boundary and probe contract.**
  ADR-0054 ends the in-process C ABI path for recognition engines; ADR-0055 makes
  conformance probes assert substance rather than presence.
- **ADR-0053 records the adoption boundary.** Documents which Optics
  `v0.0.52`→`v0.0.62` designs this host adopts and which it declines
  (display-paced presentation, partial damage, supersample mask baking, the
  dual-thread presentation engine, and the pre-fold event seam), with the
  precondition that would make each one viable.

## [0.6.3] - 2026-09-28

### Changed

- **Optics v0.0.52 alignment and glyph migration.** Updated workspace dependencies
  and CI pinned Optics reference to tag `v0.0.52` (`1778de3c`). Migrated text
  shaping and rasterization from the superseded `flux-text` / `flux-text-sys`
  bindings to Optics' unified standalone `glyph` / `glyph-sys` (Optics ADR-0106).

## [0.6.2] - 2026-09-18

### Changed

- **Optics v0.0.44 API alignment.** Updated workspace dependencies and CI pinned
  Optics reference to tag `v0.0.44`. Aligned panel rendering and icon badge
  rasterization with the converged canvas pass lifecycle (`flux_canvas_begin` /
  `flux_canvas_end`, Optics ADR-0095).
- **Git workflow automation.** Adopted automatic local-patch exclusion in the
  pre-commit hook for cross-repository development worktrees.

## [0.6.1] - 2026-09-16

### Added

- **Headless platform state decoupling and CI test resilience.** `InputMethodFrontend` and
  `InputMethodState` now encapsulate Wayland transport proxies behind an optional container and
  provide `new_headless()` constructors. State machine helpers and FIFO key queues run
  deterministically in headless containers without skipping tests (ADR-0047).

- **Idle engine worker reaping.** Engines the user once activated but no
  longer uses no longer stay resident for the daemon's lifetime. A reaper
  walk (throttled to once a minute) stops the worker process of any engine
  inactive for 15 minutes; re-activating such an engine transparently
  re-spawns it. Before this, deactivation was protocol-level only, so every
  engine ever activated kept a child process and a socketpair alive
  indefinitely.

- **Valgrind leak gate in CI.** A new `valgrind-leak-gate` job runs the
  FFI-heavy suites (`icon_badge`, `text_raster`, `panel`) under full leak
  checking with `--errors-for-leak-kinds=definite`. Suppressions cover only
  upstream libfontconfig's process-lifetime pattern cache (the same single
  rationale as optics' `lsan.supp`); a real typio- or flux-side leak fails
  the gate.

### Changed

- **Optics v0.0.42 API alignment.** Rust dependency tags and the CI native
  revision now select the same release. Canvas and text ownership use the
  release APIs; panel backgrounds use geometry and brush drawing.


- **Documentation governance upgraded to `docs-governance` v5.1.0.** The
  superseded v2 rules under `docs/dev/documentation/` are replaced by the
  mirrored standard at `docs/governance/documentation/` (protocol 5.1.0), with
  the `architecture` and `validation` profiles active and the RFC workflow
  deliberately not adopted. The repository now has one documentation tree:
  per-crate trees under `crates/typio-runtime/docs/` and
  `crates/typio-control/docs/` are retired, their living pages moved into the
  Diátaxis quadrants and their historical records preserved in
  `docs/adr/archive/` (ADR-0051).

- **Architecture blueprints and a decision registry.** Six living subsystem
  blueprints under `docs/architecture/` now describe how the system works today
  (panel rendering, input session, daemon lifecycle, engine runtime, control
  plane, workspace topology), and `docs/adr/index.md` records a decision summary
  and primary invariant per ADR so a reader can filter records before loading
  them.

- **`tools/check-docs.sh` enforces the documentation invariants.** A
  self-contained checker (bash plus the Python standard library, no network)
  verifies the governance mirror against its manifest and then enforces the
  contributor firewall, root-file exceptions, conceptual purity of
  `docs/explanation/`, directory registries, ADR registry completeness, heading
  and fence style, and relative-link integrity. It runs in CI via the new
  Documentation Governance workflow.

- **Contributor documentation restructured.** `docs/dev/` gained a charter
  index, an implementation-coordinate module map, an acceptance document with
  real cold-start user journeys, and a testing guide covering suite commands,
  the environment matrix, and CI gates. Implementation coordinates and code
  blocks were removed from `docs/explanation/`, which now stays conceptual, and
  the retired-watchdog page became a stall-containment explanation.

- **Panel typeface family is now a real setting.** `display.font_family` was documented as an
  arbitrary primary family name and exposed as a free-text field in the settings application,
  but the implementation was an empty function: the setting persisted and had no effect. The
  text stack exposes a fontconfig *family class*, not a free-form family selector, so the
  setting is now modelled as exactly that — `default`, `sans`, `serif`, or `mono` — applied
  through `flux_text_set_default_family`, with a dropdown in the settings app and per-codepoint
  fallback unchanged. An unrecognised value logs a warning and falls back to `default`
  (ADR-0050; supersedes the arbitrary-family reading of ADR-0016).

- **Configuration is TOML-only.** Removed the undocumented "INI-like" fallback dialect that
  `Config::parse` tried when a TOML parse failed. It could mask a malformed file as a
  successfully-loaded partial configuration instead of reporting a parse error, and nothing in
  the project documented or wrote it. A non-TOML document is now always `ConfigError::Parse`
  (ADR-0049).

- **One documentation tree.** The per-crate `docs/` trees under `crates/typio-runtime/` and
  `crates/typio-control/` are retired. Live content moved to the repository `docs/` tree
  (engine protocol reference, engine contract, configuration system, voice input, engine-author
  guide, CLI reference); historical decisions moved to `docs/adr/archive/framework-core/` and
  `docs/adr/archive/cli-control/` with numbering preserved; the duplicated `dev/`, `how-to/`,
  and `reference/` pages were superseded by `docs/dev/`, `docs/how-to/`, and `docs/reference/`
  (ADR-0051).

- **Historical porting notes removed from shipping source.** Module docs and comments across the
  daemon, runtime, and platform crates described each module as a "port" of a C file that no
  longer exists in the repository, and compared current behaviour against a "C version" that
  cannot be read. These now describe what the module *is*. The same pass removed stale crate
  names (`typio-core`, `typio-host`, `typioctl`, `typio-vet`, `typio-wayland`) from source
  comments, crate descriptions, and build scripts.

- **`TIP v1` corrected to `TIP v3` in user-facing documentation.** The wire protocol has been
  version 3 since ADR-0031 (`language.*` namespace, `daemon.status.activeLanguage`,
  `language.changed`), and the reference page already documented v3 behaviour under a v1 title.
  `docs/index.md`, `docs/reference/{cli,ipc-protocol,glossary,stability}.md`,
  `docs/how-to/{troubleshooting,communicate-over-uds}.md` now say v3.

- **Modern Optics v0.0.37 and Lens alignment.** `typio-settings` now aligns with modern Optics
  v0.0.30+ component architecture (ADR-0081/ADR-0082 in Optics), replacing deprecated title and
  collapsing primitives with explicit heading levels and state-managed section disclosures.
  Workspace dependencies and CI pinning updated to Optics `v0.0.37` (ADR-0048).

- **Tightened 50 ms keystroke budget.** Replaced the broad 100 ms timeout for `process-key`
  with a dedicated 50 ms `ENGINE_KEY_TIMEOUT`, halving worst-case event-loop freeze under engine
  stalls before asynchronous poison recovery kicks in (ADR-0048).

- **Crate nomenclature alignment.** Renamed workspace crates to accurately
  reflect their system responsibilities: `typio-core` is renamed to
  `typio-runtime` (headless state machine and engine scheduler), `typio-host`
  is renamed to `typio-daemon` (producing the `typio` daemon binary), `typioctl`
  is renamed to `typio-control` (producing the `typioctl` control CLI binary),
  and `typio-vet` is renamed to `typio-engine-check` (producing the
  `typio-engine-check` binary for engine conformance and validation).

- **Poisoned engine workers respawn asynchronously.** A crashed engine is now
  respawned and re-initialised on a detached thread instead of inside the next
  `process_key` call on the main loop. While the recovery is in flight, keys
  pass through to the focused application, so an engine crash can no longer
  freeze the keyboard for the duration of a spawn + init while the keyboard
  grab is held. Repeated respawn failures now back off exponentially
  (1→2→…→64 s), so an engine that crashes on startup is retried roughly once
  a minute instead of once per keystroke; a successful request resets the
  backoff, and explicit engine reload clears it.

- **SHM buffer release tracking rides in wayland user-data.** Each panel
  `wl_buffer`'s busy flag is now passed as the buffer's own user-data at
  `create_buffer` time and handed straight to the release handler, replacing
  the global proxy-pointer-keyed registry. This removes an address-reuse
  race where a late `release` for a destroyed buffer could clear the wrong
  (new) buffer's flag, and deletes the second bookkeeping structure that
  had to be kept in sync on every pool reallocation.

- **Bounded panel framebuffer.** The candidate panel and status banner now
  cap their extent at 16384 logical px wide / 4096 px tall. Candidate rows
  wider than the cap render a fitting prefix plus a `⋯` overflow marker;
  over-long banner labels are truncated with `…`. Previously a buggy or
  hostile engine could imply multi-gigabyte `fallocate`+`mmap` attempts per
  frame (contained by failure handling, but attempted) and arbitrarily
  expensive full-frame clears/downsamples per keystroke.

- **One host-wide modifier bit layout.** The platform layer now maps the
  compositor's keymap-dependent xkb modifier mask to the host `Modifiers`
  layout by querying xkb modifier names once per event batch. Downstream
  consumers (engine modifier mask, switch chord, repeat gate) no longer mix
  raw xkb wire bits with host constants.

- **Tray badge renders dedup on the attempted text.** `set_badge` now
  remembers the last badge text it tried to render even when the render
  produced no pixmaps (missing glyph coverage, degraded text backend), so an
  uncoverable badge is not re-rasterised — a full flux-text context
  lifecycle — on every tray refresh.

- **Optics cross-repository development worktree setup.** The workspace now
  declares canonical tagged Git dependencies for Optics (`flux-sys`,
  `flux-text-sys`, `iris`, `iris-sys`, `lens-sys`), accompanied by
  `.cargo/optics-local.toml` for local `[patch]` workflows in a linked
  development worktree (`../typio-dev` on `dev`), `.githooks/pre-commit` to
  prevent accidental commits of local lockfiles, and
  `docs/dev/optics-dev-worktree.md`.

### Removed

- **Dead lifecycle and state-machine code.** Removed the never-wired
  `boundary` module, the `classify_done`/`DoneAction` classifier and the
  unused routing-guard predicates superseded by `reduce`/`diff`, the
  unproducible `GrabResourceState::Broken` readiness state, the six
  unconstructed `KeyTrackState` variants, the vestigial
  `LifecycleEvent`/`LifecycleCallback` channel (facts are the real channel),
  and the dead `sync_physical_modifiers` / chord helper predicates.

- **Legacy configuration dialect and other dead shims.** Removed the INI-like
  parser (`config/parse.rs`), the unimplemented `TextRaster::set_preferred_family`
  no-op, the unused `LISTEN_BACKLOG` constant, and the never-consumed
  `foreign_toplevel_v1` protocol bindings together with the vendored
  `protocols/ext-foreign-toplevel-list-v1.xml` (ADR-0049/ADR-0050).

- **Blanket lint escape hatches.** The crate-wide `#![allow(unsafe_op_in_unsafe_fn)]`
  in `typio-daemon` and `typio-host-platform` is gone; the five remaining
  `unsafe fn` bodies in the panel now carry explicit `unsafe {}` blocks with
  `# Safety` contracts. The blanket `#![allow(dead_code)]` on generated build
  info and on the protocol bindings is gone; the one remaining allow is scoped
  to `WaylandObjects` with a stated reason (bound proxies kept alive for
  ownership).

### Fixed

- **Shortcut handoffs preserve keyboard event order and press ownership.**
  Multiple text-state `done` events no longer erase a focus boundary. Keys,
  modifier samples, and boundaries share one ordered stream, including while
  inactive. One virtual-keyboard ledger pairs releases and fences obsolete
  presses. Removed duplicate synthetic-release markers and unused per-key
  generation arrays. Forwarded keys use application-native repeat; host repeat
  is limited to consumed, XKB-repeatable, physically held keys and stops on
  focus or blocking-modifier changes. Regression coverage exercises 2,048
  dispatch partitions of Ctrl+W handoffs (ADR-0052).


- **Undocumented panel indicator settings.** `display.indicator_enabled` and
  `display.indicator_duration_ms` were read by the daemon but absent from the
  configuration reference, so the only documented way to control the transient
  mode indicator was to read the source. Both keys are now documented, along
  with the real accepted range and fallback behaviour of
  `display.anchor_probe_timeout_ms`, which the reference had stated incorrectly.

- **Documentation corrected against the code.** The retired-watchdog page, the
  modifier-key path, the Panel source map, and the engine-contract key results
  now match the implementation; where behaviour diverges from an accepted ADR
  (modifier `PASS_THROUGH` handling, `Restart=` in the systemd unit), the
  divergence is stated in the page and in the matching blueprint rather than
  being papered over.

- **Level-triggered input context focus reconciliation.** Fixed an intermittent
  issue where typing would produce engine composition but the candidate popup
  window remained missing until switching away to another window and back.
  `FocusController::diff` now reconciles level differences between desired grab
  state and live `router.is_focused()` / `actual.ic_focused`, ensuring `focus_in`
  is applied if the input context ever fell out of sync with an active grab.
  Additionally, `InputMethodState` now tracks pending batch activation across
  reactor dispatch boundaries so `Event::Done` reliably records activate facts.

- **Tray badge flux-text context leak.** Rendering a language badge whose
  size ladder produced no visible coverage at some size returned early and
  skipped `flux_text_destroy`, leaking the full flux-text context (16 MiB
  host-coverage atlas plus the FreeType/HarfBuzz/fontconfig backend) on
  every tray refresh. Because an empty pixmap set also disabled the tray's
  badge dedup, the leak repeated on each mode/engine/language switch —
  ~130 MiB over a few dozen switches. The context and per-size canvas are
  now RAII-guarded so every exit path releases them; verified leak-free
  under valgrind (the only residual definite leak is upstream libfontconfig's
  process-lifetime pattern cache, already suppressed in `optics`).

- **Super now suppresses auto-repeat.** The raw xkb wire mask places Super
  (Mod4) at a bit position the host layout read as NumLock, so holding Super
  never suppressed auto-repeat and Super chords were misread. The named-xkb
  mapping above fixes the bit positions for any keymap.

## [0.6.0] - 2026-08-03

### Added

- **Typed engine contracts.** The zero-dependency `typio-engine-protocol`
  crate now owns fd 3 framing and typed handshakes, requests, replies, schema,
  modes, and composition records. `typio-engine-manifest` is the shared parser
  and validator used by the daemon and conformance tooling. `HostHello` carries
  the daemon's exact config, data, and state roots so command-line overrides do
  not leak through ambient-process assumptions.

- **Inactive engine schema discovery.** Engine workers now publish typed
  `SCHEMA` records in EngineHello. The host probes executable manifests during
  discovery, validates each `engines.<name>.*` namespace, atomically replaces
  the engine's dynamic schema, and removes it on unload. Heavy engine
  construction begins only after HostHello, so settings and strict TIP config
  validation can inspect inactive engines without loading dictionaries or
  models.

- **Process-engine command surface.** `engine.describe` and `engine.invoke`
  now use bounded, hex-encoded `list-commands` and `invoke-command` Engine
  Protocol operations.
  Explicit command discovery or invocation instantiates an inactive worker,
  making engine-owned setup actions such as Sherpa-ONNX model installation
  reachable from `typioctl` and the settings client.

- **Rust graphical settings application.** `typio-settings` now lives in the
  Cargo workspace and uses Iris/Lens/Flux from the sibling `optics` checkout.
  It edits schema-backed engine, language, shortcut, and advanced settings over
  TIP, preserves comments while updating Panel values in `platform.toml`, and
  installs a desktop entry, AppStream metadata, and icon. `typioctl` and the
  GUI share the new `typio-client` framing and event-subscription crate
  (ADR-0045).

- **Runtime log-level control via `SIGUSR1`/`SIGUSR2`.** `SIGUSR1` raises the
  running daemon's log floor one step (`info`→`debug`→`trace`); `SIGUSR2`
  resets it to the startup level — no restart needed to capture a verbose
  trace of a live repro. This makes the behavior documented in
  `docs/reference/cli.md` real (the filter is now a hot-reloadable layer; the
  signal handlers only flag the request, and the non-async-signal-safe reload
  runs on the main loop).
- **Super+V voice push-to-talk.** The host records bounded 16 kHz mono audio
  through `pw-record`, sends it to the active voice engine, commits the
  transcription, and reports recording and inference state in a dedicated
  voice status banner.
- **Candidate-panel performance tracing.** The `typio.panel.perf`,
  `typio.panel.shm`, and `typio.panel.scheduler` targets expose layout, SHM
  reservation, CPU draw, supersample resolve, byte-swap, attach, and dirty-state
  convergence timing. See [How to Diagnose Candidate-Switching
  Lag](docs/how-to/diagnose-candidate-lag.md).

### Changed

- **Rust-native runtime ownership.** The daemon now drives `typio-core`
  through owned Rust values and explicit event queues. Instance, input-context,
  configuration, registry, and voice lifetimes no longer cross raw pointers,
  callback user data, or FFI vtables.

- **Production-boundary engine vetting.** `typio-vet` now starts the manifest's
  real worker executable, communicates through its private fd 3 channel, and
  validates identity, schema, lifecycle, availability, modality, shutdown,
  and resource bounds as a black-box process. Each run receives isolated
  temporary config, data, and state roots.

- **Wayland runtime loop split into cohesive reactor drivers.** Named poll
  sources and deadline reduction, ordered keyboard/text processing, and
  candidate Panel convergence now live in separate modules. The main loop keeps
  only I/O preparation and explicit phase ordering; UDS readiness is dispatched
  in the same reactor step instead of the following iteration. One-shot status
  timers now keep their timerfd and armed state in one object without redundant
  poll deadlines, and Panel scheduling uses only the states the SHM presentation
  path can actually reach.

- **Dropped the `lazy_static` dependency in favor of `std::sync::LazyLock`.**
  `typio-core` and `typio-vet` no longer depend on the `lazy_static` crate;
  their once-initialized globals now use the standard-library `LazyLock`
  (stable since Rust 1.80), and the test-only `static mut` capture slot in
  `typio-core`'s input-context tests was rewritten as a `Mutex`-guarded
  `Send` newtype to remove the last `static mut` from the crate.
- **Runtime and engine-contract crates consolidated in the host workspace.**
  `typio-core`, `typio-engine-protocol`, `typio-engine-manifest`, and
  `typio-vet` now live under `crates/`, so runtime, wire-contract, discovery,
  conformance, and host changes can land atomically.
- **`typioctl` moved into the main Typio workspace.** The command-line client
  now builds as `cargo build -p typioctl` from this repository, so TIP/UDS
  client changes can land atomically with daemon protocol changes.
- **Unified all runtime diagnostics onto `tracing`.** Every `eprintln!`
  used for daemon logging (startup self-check, lifecycle, indicator, panel,
  voice, tray, config-watcher, Wayland I/O errors) now goes through
  structured `tracing` events with `typio.<subsystem>` targets and proper
  levels, so `RUST_LOG`, `-v`/`-vv`, and runtime `SIGUSR1`/`SIGUSR2` control
  all of it uniformly. The
  previously always-printed `indicator:`/`panel:`/`voice:` lines are now
  `debug`, so default operation is quiet; startup and lifecycle stay at
  `info`. CLI verbosity now maps to `info`/`debug`/`trace` (matching
  `docs/reference/cli.md`), correcting the prior `warn`/`info`/`debug`. The
  only remaining direct stderr write in daemon runtime is the pre-logging CLI
  argument error.
- **Log output is colorized only on a terminal.** When stderr is the systemd
  journal or a redirected file, ANSI escapes are now suppressed, so captured
  logs are plain text.
- **Frontend watchdog defaults are lighter.** The watchdog now starts
  disarmed and is armed only while an input field is focused; while armed, its
  coarse sampling interval is 2 s instead of 1 s. Idle operation keeps zero
  watchdog wakeups, and focused operation keeps the grab-stall safety net with
  lower sampling overhead.

### Removed

- **Retired host and engine C ABI.** `typio-abi`, public C headers,
  `libtypio.so`, pkg-config metadata, exported factories, vtables, and dynamic
  engine loading have been removed. Isolated Typio Engine Protocol workers are
  now the sole engine boundary; TIP remains the separate client IPC surface
  (ADR-0046).

- **Host watchdog.** The background thread that sampled the main loop's stage
  progress and `SIGKILL`ed the daemon on a 3 s stall has been removed entirely
  (ADR-0041). An audit found every main-loop stage non-blocking or already
  bounded (engine IPC at 100 ms, Wayland I/O non-blocking, GPU present removed
  by ADR-0040), so the watchdog guarded no live risk yet cost 327 lines and 39
  intrusive `set_stage` annotations across the main loop. The one genuine
  unbounded blocking point it covered — config-file `read_to_string` on a
  stalled NFS/FUSE mount — is now bounded at 2 s at the source
  (`Config::load` reads on a short-lived thread with a channel
  timeout). The per-draw `heartbeat`/`before_present` callbacks were removed
  from `FluxPanel::draw_candidates` / `draw_status_banner`, and the unused
  `watchdogArmed` IPC field was dropped. Supersedes ADR-0004 (watchdog part),
  ADR-0024, ADR-0037.


- **Candidate Panel no longer uses a Vulkan/dma-buf present path.** It renders
  to flux's CPU canvas (`flux_canvas_cpu_*`), shapes text through flux-text's
  host-resident coverage atlas, and attaches host-owned SHM buffers;
  `panel_dmabuf.rs` and the `linux-dmabuf-unstable-v1` protocol XML are gone.
- **Watchdog `Present`-stage elevated threshold dropped.** `flux_surface_read_pixels`
  is no longer in the panel path, so the 15 s `PRESENT_STUCK_MS` that guarded a
  GPU-fence/readback stall is gone; every non-restful stage uses the single
  `STUCK_MS` window. `LoopStage::Present` stays as a non-restful stage.
- **Over-engineering cleanup in the panel subsystem.** Removed the orphan
  `core/registry/policy.rs` (a 5-line dead placeholder with zero references),
  and rewrote stale comments in `panel_present_gate` / `panel_shm` /
  `input_method` / `watchdog` that still described the removed Vulkan swapchain
  as the present path.
- **`typio-vet` no longer ships a hand-rolled SVG validator.** The
  `validate_svg` / `balanced_tags` mini-XML-parser (~110 LOC) was removed; SVG
  well-formedness is the compositor renderer's job. Icon name, asset-presence,
  and placement checks (which catch real packaging bugs) remain.

### Fixed

- **Focus-handoff key and candidate recovery.** Active-to-active input-field
  handoffs now synthesize releases for keys forwarded by the old field and
  stop its repeat chain, preventing Firefox `Ctrl-W` from repeating `W` into
  an input on the next tab. Reactivation also invalidates the candidate
  Panel's submitted-frame cache and re-presents unchanged candidates, so
  switching windows cannot leave a compositor-unmapped popup missing until
  the next focus cycle.

- **Correct input-method `done` diagnostics.** Typio no longer treats
  compositor `done` events as acknowledgements of `commit(serial)` requests.
  The event applies updated text-input state, so a compositor that correctly
  sends no new state after a preedit update no longer triggers a false timeout
  warning or an unnecessary reactor deadline.
- **Sharp candidate UI on scaled Wayland outputs.** The panel now consumes
  `wp_fractional_scale_v1` hints and rasterizes its text and status banners at
  the compositor's preferred output scale instead of letting the compositor
  enlarge a 1× buffer.
- **Idle daemon now exits promptly on signals and tray actions.** The Wayland
  reactor now polls a shared `eventfd` for `SIGINT`/`SIGTERM`, runtime
  `SIGUSR1`/`SIGUSR2` log-level changes, and cross-thread tray or engine-state
  events. A signal delivered to a zbus worker can no longer leave the main
  thread blocked forever in `poll(2)`, which previously let timed-out test
  daemons survive and register duplicate Typio tray icons. UDS-only and
  UDS-bind-failure modes use the same wakeup path without periodic polling.

- **Failed process handshake schema rollback.** A first-time worker spawn that
  fails after publishing EngineHello now removes the schema it just installed,
  preventing stale fields and duplicate-registration failures in embedding
  hosts. Schemas from a completed discovery probe remain available.

- **Reproducible CI dependency and security gates.** CI now checks out the
  Optics sibling at a fixed commit in the path Cargo actually resolves, runs
  Clippy across all targets, and rejects RustSec advisories through a dedicated
  `cargo audit` job.

- **Wayland XML scanner dependency vulnerabilities.** The Wayland code
  generator now vendors the published `wayland-scanner 0.31.10` source with
  upstream's `quick-xml 0.41` compatibility fix, addressing
  RUSTSEC-2026-0194 and RUSTSEC-2026-0195 without adopting unreleased scanner
  API changes.

- **Owned input-context teardown.** `KeyboardRouter` now owns its boxed
  `TypioInputContext`, eliminating the former duplicate raw-pointer ownership
  path and making context destruction single-owner safe Rust.

- **Candidate Panel navigation no longer performs avoidable full-frame work.**
  The Panel reserves a free SHM buffer before CPU drawing, lazily allocates its
  first real content extent, and shrinks quantized framebuffer capacity after
  unusually wide pages. Contributor/CI native builds now use
  `debugoptimized`, bare Cargo builds default to the Meson release tree, and
  Cargo release builds reject a Meson Flux tree that reports optimization
  level zero, so an environment left pointing at `../optics/build` cannot
  silently produce a slow daemon (ADR-0044).

- **Fast adjacent keys no longer leave inline preedit one letter behind.** Pure
  preedit now uses a latest-wins 2 ms quiet window with a fixed 4 ms maximum,
  so two keys split across adjacent reactor steps submit only the newest
  value without waiting indefinitely for compositor `done`. Candidate state
  remains immediate, real commit text still bypasses the delay, and the
  deadline participates in `poll(2)` so idle operation gains no periodic wakeup
  (ADR-0043).

- **Stuck Space (and other keys) after release during Rime composition.** When a
  key press was forwarded to the focused app via the virtual keyboard but the
  engine later "consumed" the matching release, the host skipped
  `forward_key(release)`. The application then kept auto-repeating the key
  forever (most visible as continuous spaces after releasing Space mid-spelling).
  Per-key `KeyTrackState` is now updated on forward/consume, and any release
  whose press was forwarded is always paired through the virtual keyboard.
  Soft-pause also synthesizes releases for held forwarded keys so focus loss
  cannot leave the app with a stuck key.

- **Process-worker cold-start failures and missing mode recovery.** Three root
  causes are addressed:
  1. **IPC timeout was a flat 100 ms for all requests.** `init`/`reload-config`
     on a cold Rime deploy can take seconds; the 100 ms budget caused a spurious
     timeout that left the socket mid-frame, cascading into permanent transport
     errors for every subsequent request (keys leaked, availability reported
     `Failed`, mode never published). Timeouts are now per-operation: 5 s for
     metadata/schema HELLO, 60 s for cold `init`, 5 s for `reload-config`,
     120 s for voice `process-audio`, 500 ms for focus/reset/mode queries, and
     100 ms for `process-key`/`availability`.
  2. **No transport-error recovery.** A single timeout or response-id mismatch
     poisoned the socket permanently — every later request on the same worker
     failed. The `ProcessEngine` now tracks a `poisoned` flag; on transport
     error the child is killed and the flag set. The next `with_engine` call
     transparently respawns a fresh worker (spawn + HELLO + init), so the
     daemon self-heals instead of staying broken for the rest of the session.
  3. **Empty mode ids are ignored safely.** The runtime drops invalid empty
     mode identities without corrupting its last-known mode; protocol workers
     publish a non-empty active mode once initialized.

- **Logging robustness and predictable level filtering.** Three issues in the
  logging path are fixed. (1) The daemon's verbosity filter was built from two
  competing directives — a hidden `INFO` default plus a bare level floor —
  whose interaction could silently cap or contradict the `-v`/`-vv` floor and
  `RUST_LOG` overrides. It is now a single `EnvFilter` directive
  (`<floor>,<RUST_LOG>`), so the CLI floor and per-target `RUST_LOG` refine
  each other with no hidden default. (2) Runtime records now use the `log`
  facade and `tracing-log` bridge, removing the callback mutex, manually owned
  sink, and cross-allocator message path. Host and runtime diagnostics share
  one filter and writer.

- **Voice recording and inference reliability.** Voice inference now owns a
  stable snapshot of its engine process, so switching, reloading, or unloading
  an engine cannot invalidate an in-flight job. Recording is bounded to 60
  seconds, the engine-protocol payload limit is 8 MiB, worker cold starts and
  transcription requests have operation-specific timeouts, and poisoned voice
  workers recover during availability checks. Full transcription text is no
  longer written to daemon logs.

- **Configuration control-plane correctness.** `config.get` and `config.list`
  now return real typed values and accurate `user`/`default` sources across the
  complete schema. Writes use strict schema validation, array values remain
  arrays, unset restores defaults, persistence errors reach the client, and an
  invalid on-disk reload preserves the last known-good config. Engine config
  changes now reach process engines, including deferred voice reloads, using
  the exact host-owned config root advertised in `HostHello`.

- **TIP and engine lifecycle robustness.** The Unix socket now fails closed on
  peer-credential errors, bounds read/write queues, resumes partial nonblocking
  writes, and supports responses up to the documented 1 MiB frame limit.
  JSON-RPC envelopes and response ids are validated, and `typioctl` applies
  read/write timeouts. `engine.load` and prevalidated `engine.reload` now drive
  the live registry instead of returning a fixed unsupported error.

- **Engine reload finds startup manifests.** The Rust host now retains its
  resolved engine search directories inside `TypioInstance`, so TIP
  `engine.reload` can locate an installed manifest after normal startup instead
  of searching an accidentally empty directory list.

- **Removed preedit wait-on-`done` serial gate.** Holding pure preedit until
  compositor `done` was a same-serial workaround that made composition lag;
  `done` is a compositor state boundary, not a text-commit ack. ADR-0042 batch
  coalesce remains the only host-side preedit merge (pending-key drain).
- **Fast Rime preedit/candidate updates now use staged text-input transactions.**
  The keyboard router no longer maps every composition output to an immediate
  `zwp_input_method_v2.commit(serial)`. Composition-only preedit bursts are
  coalesced to the latest value for the pending-key drain, while commit text is
  flushed before the next key to preserve order. The old direct
  `*_and_flush()` helpers were removed so text payloads go through
  `InputMethodState::text_transaction_and_flush()` (ADR-0042).
- **Host-managed candidate navigation boundaries.** Candidate Up/Down
  navigation now sends PageUp/PageDown to the engine at page edges so Rime can
  page forward/backward, and host-local highlight moves keep typio-core's
  selected candidate in sync with the panel.
- **Candidate panel CJK font fallback.** The CPU text renderer now prefers a
  consistent sans CJK face for Han, kana, and Hangul candidates instead of
  accepting the first system font that happens to cover each codepoint. The
  candidate row also grows from measured glyph metrics, preventing oversized
  fallback faces from appearing misaligned or clipped in the fixed-height row.
- **Candidate panel viewport after moving between scaled outputs.** When a
  visible candidate panel moves from a 1× output to a 2× output with the same
  logical content size, the panel now re-sends the `wp_viewport` physical
  source rectangle instead of reusing the old 1× crop. This prevents the 2×
  render from being clipped to only the top-left quarter of the panel.
- **Keyboard indicator and voice status banner shared one lifecycle.** Voice
  status now uses its own popup owner and auto-hide timer, so language-switch
  feedback and voice-state feedback do not clear each other or affect each
  other's recency gates.
- **Candidate Panel presentation no longer blocks on compositor recycling.**
  The Panel renders through flux's CPU canvas and flux-text host coverage,
  reserves from a host-owned triple-buffered `wl_shm` pool, and attaches with a
  non-blocking Wayland commit. Busy buffers skip CPU drawing and retain only the
  newest dirty candidate snapshot. There is no Vulkan WSI, dma-buf, GPU
  readback, or frame-callback pacing in the Panel path.

## [0.5.4] - 2026-06-25

### Fixed

- **Ctrl+Shift+V (and other Ctrl+Shift+key shortcuts) wrongly triggered the engine switch.** The Ctrl+Shift engine-switch chord fired on the keypress that *completed* the modifier set — i.e. the moment Shift went down while Ctrl was held, before any further key. So Ctrl+Shift+V switched input methods instead of pasting. The chord is now **release-triggered**: it fires only when the modifiers are released with no non-modifier key having joined the gesture, so Ctrl+Shift+V and friends pass through to the application.
- **Candidate panel intermittently froze (preedit and ↑/↓ stopped updating).** A `wl_surface.frame` callback was armed *after* `flux_frame_present` had already committed the surface, but a frame request only takes effect on the next commit — which the present throttle suppressed. The throttle's clearing callback was therefore gated behind a present the throttle itself blocked, so `panel_frame_pending` could stick forever and every later update was skipped (while the engine kept handling keys, so select+space still worked). `arm_panel_frame_callback` now commits the surface after arming the request, guaranteeing the `done` callback arrives.
- **Panel corners rendered black instead of transparent.** Restored the transparent canvas clear so the rounded corners show the window behind the panel; this pairs with flux ≥ 0.2.3 negotiating a non-opaque composite-alpha mode.

### Changed

- Bumped `flux-sys`/`flux-text-sys` to `v0.1.1` (adds the `flux_text_style.italic` field) and removed the now-dead `FRAME_CALLBACK_FALLBACK` constant and `panel_present_fallback_remaining_ms` plumbing.

## [0.5.3] - 2026-06-24

### Added

- **Rounded corners for UI panel.** The candidate panel and status banner now have an 8px border radius and a transparent canvas clear, making the host UI look much more modern.

### Fixed

- **Watchdog SIGKILL from Vulkan swapchain exhaustion.** Typio's 100ms `FRAME_CALLBACK_FALLBACK` repeatedly submitted frames when Wayland compositors legitimately dropped `wl_surface.frame` callbacks (e.g. while occluded or unmapped). This exhausted the `vkQueuePresentKHR` swapchain and deadlocked the main thread. We removed the unsafe fallback entirely to strictly respect Wayland back-pressure.
- **Lost frame callbacks after panel hide.** Calling `hide()` on a panel detached its Wayland buffer but left the internal `panel_frame_pending` flag armed. We now invoke `clear_panel_frame_callback()` across all hide paths, ensuring subsequent panel shows do not hang waiting for a dropped frame callback.

## [0.5.2] - 2026-06-24

### Fixed

- **First Ctrl+Shift sometimes didn't switch language after typing.**
  The chord gate that suppresses the switch while a non-modifier key is
## [0.5.1] - 2026-06-24

### Fixed

- **Event loop polling timeout caused 100ms UI stutters.**
  Removed the hardcoded 100ms `poll` fallback timeout which caused unnecessary CPU wakeups and delayed UI updates. It now calculates the exact deadline using a new `panel_present_fallback_remaining_ms` method, enabling precise `-1` indefinite blocking.
- **Excessive heap allocations during candidate rendering.**
  `candidate_number_label` now returns statically allocated strings (`Cow<'static, [u8]>`) for candidate indices 1-10, entirely eliminating heap allocations and GC pressure in the critical Wayland presentation loop.

## [0.5.0] - 2026-06-23

### Changed

- **The Ctrl+Shift switch chord now cycles languages, not engines.**
  Pressing the chord advances to the next enabled language and reuses the
  keyboard engine you last used for it (tracked by libtypio's new
  per-language memory). When fewer than two languages are enabled/declared
  the chord falls back to cycling keyboard engines, so single-language
  multi-engine setups keep working. The indicator and tray-icon badge now
  reflect the active keyboard's language after any engine switch.

### Fixed

- **Candidate panel froze and was SIGKILLed by the watchdog during rapid
  candidate paging.** flux reverted its async present thread (Mesa's
  Wayland WSI dispatches `wl_display` events inside `vkQueuePresentKHR`
  and raced the loop), restoring synchronous present on the main thread.
  That left the daemon presenting once per composition callback during
  paging; once the compositor fell behind releasing swapchain images a
  single `vkQueuePresentKHR` blocked the main loop past the watchdog's
  15 s `Present` threshold and the process was killed. The panel now
  arms a `wl_surface.frame` callback after each present and skips the
  next present until the compositor acks, keeping the present rate at
  the compositor refresh rate so the swapchain never exhausts free
  images and present never blocks. Candidate updates during the wait
  coalesce into the next frame. A 120 ms fallback clears the throttle
  if a compositor drops the callback (off-screen popup).

- **CJK Extension-B (and other rare-coverage) ideographs rendered as
  tofu.** flux-text's per-slot font chain capped at the top-8
  `FcFontSort` family results, which excluded the fonts covering rare
  scripts — on a typical system the only CJK Extension-B fonts rank
  beyond the top-8 sans-serif sort. Fixed in flux 0.2.1: uncovered
  codepoints now trigger a charset-targeted `FcFontSort` that lazily
  loads a covering font as a patch face. Delivered by upgrading the
  flux runtime library; no host code change.

## [0.4.1] - 2026-06-23

### Fixed

- **`xtask install` now places icons under the `hicolor` theme level.**
  The walk previously started inside `data/icons/hicolor/`, so the
  relative path lost the `hicolor` segment and icons landed at
  `<prefix>/share/icons/scalable/apps/typio-*.svg`. That path is not on
  the freedesktop icon-theme search path, so Gtk/Qt tray lookups
  silently failed at runtime. The walk now starts at `data/icons/` so
  `hicolor/scalable/apps/…svg` is preserved end-to-end and the install
  lands at `<prefix>/share/icons/hicolor/scalable/apps/…svg`.

## [0.4.0] - 2026-06-23
- **`flux-sys`, `flux-text-sys`, `libtypio`, and `typio-abi` are now git
  dependencies instead of sibling-checkout path dependencies.** The previous
  `path = "../../flux/crates/flux-sys"` and `path = "../libtypio"` assumed a
  specific local directory layout (`/home/.../projects/{flux,typio/libtypio}`)
  that did not exist outside one developer's checkout — `cargo build` from a
  fresh clone failed before reaching the first compile. The deps now point at
  published tags on GitHub:
  - `flux-sys`, `flux-text-sys` → `ming2k/flux-rs` tag `v0.1.0`
  - `libtypio`, `typio-abi` → `typio-ime/libtypio` tag `v0.5.0`
  Cargo.lock pins the exact sha; `cargo publish`/packaging flows now work.
- **`panel.rs` now imports `flux_text_*` symbols from `flux-text-sys`
  (the correct crate) instead of `flux-sys`.** The previous
  `flux_sys::flux_text_measure` / `flux_text_draw` / `flux_text_style` /
  … references never compiled — they referenced symbols that are not in
  libflux (they live in the sibling libflux-text, which has its own bindgen
  crate). Pointer-cast seams added at the three `flux_text_draw` call sites
  and at `text_desc.device` assignment, matching the ABI-identical-pointer
  pattern documented in `flux-text-sys/wrapper.h`. `flux_result_is_ok`
  generalised to `fn <T>(r: T) -> bool` so it accepts either crate's
  `flux_result` enum.

### Added

- **Host-managed candidate selection is now wired (ADR-0012, opt-in).**
  `typio_input_context_commit_candidate`. The pure decision lives in
  `candidate_guard::classify_host_selection` (unit-tested in isolation)
  and the effectful layer in `KeyboardRouter::try_host_selection`.
  Engines that have not opted in are untouched — the Rust port
  deviates from the C ancestor's "intercept arrows by default"
  behaviour to avoid taking over navigation from engines adapted to
  running un-intercepted on this daemon.

### Changed

- **Engine registration switched to libtypio's native Rust API.**
  `App::init` now drives engine discovery through `EngineLoader::load_dir`
  + `TypioInstance::registry_rust_mut` (the mutable Rust accessor added
  to libtypio's Unreleased section), instead of the C ABI
  `typio_registry_register_engine_process` path. EngineLoader is the
  only registration path exercised by the daemon now — capability
  negotiation, language propagation, and `ProcessBackend` construction
  happen in one place. `LoadDirReport::registered` now carries
  `Vec<RegisteredEngine>` (name + type) instead of a bare count so the
  host can keep its "registered N keyboard(s), M voice(s)" log line
  without re-scanning manifests.

- **`app/mod.rs` split further: `app/cli.rs` + `app/signals.rs`.** The
  1004-line daemon file drops to 780 lines by extracting two cohesive
  concerns: CLI parsing (`Cli` + `AppOptions` + the `From<Cli>` impl)
  and signal plumbing (the `SHUTDOWN_FROM_SIGNAL` flag,
  `MODE_CALLBACK_TX` OnceLock, `signal_handler`, `mode_changed_trampoline`,
  and `install_signal_handlers`). `app/mod.rs` now owns lifecycle only.

- **`app.rs` split into `app/` directory (2096 → 1004 lines + 3
  submodules).** The monolithic daemon file is now `app/mod.rs` (App
  struct + init + lifecycle) + `app/event_loop.rs` (the per-tick
  pipeline) + `app/indicator.rs` (banner trigger/render/hide) +
  `app/tray.rs` (registry mutations for tray menu actions). Methods
  stay on `App` via multiple `impl` blocks.

- **`InputMethodState` composition fields extracted into
  `CompositionState`.** The 5 cohesive composition-projection fields
  (`candidates`, `selected_candidate`, `host_managed_selection`,
  `composition_seq`, `pending_commit`) now live on a sub-struct
  accessed as `state.composition.<field>`, reducing the god-struct
  surface and grouping the engine-published state.

- **`PENDING_COMPOSITION` 5-tuple replaced with a named struct.**
  `PendingComposition` (`router.rs`) documents the staged fields by
  name instead of by tuple position.

- **Skip redundant preedit Wayland round-trips on candidate navigation.**
  `drain_composition` now consults the previously-stubbed
  `text_ui_state::text_ui_plan_update` and suppresses the
  `set_preedit_string` + `commit` request when the engine reports the
  same preedit text and cursor as the last composition — the canonical
  Up/Down arrow case, where only the highlighted candidate moves. Per
  arrow press this saves one synchronous Wayland round-trip that the
  compositor had to round through the focused text field.

- **Cache candidate-row measurements across panel flushes.**
  `FluxPanel` now memoises `flux_text_measure` results keyed on the
  candidate strings + render scale; both `ensure_candidate_size`
  (sizing) and `draw_candidates` (per-item placement) consult the
  cache. The Up/Down arrow navigation case — same candidates, only the
  selected index moved — now skips the per-candidate measure FFI loop
  entirely on every redraw.

- **Hot-path `eprintln!` migrated to structured `tracing`.** Grab
  create/destroy, Activate/Deactivate, keymap load/events, panel
  hide/skip-hide decisions, focus-out hide, and the watchdog
  stuck-stage warning now emit through `typio.wayland.*`,
  `typio.panel.host`, and `typio.watchdog` targets, controlled by
  `RUST_LOG` like the rest of the daemon. The unconditional
  stderr-write lock is no longer on the per-keystroke path.

- **Lazy candidate snapshot in the panel-update tick.** The event loop
  now reads only cheap scalars (schedule state, selected, composition
  seq, candidate count) every tick and defers the `Vec<String>` clone
  to the rare flush path, eliminating an allocation per Idle tick.

### Removed

- **C-ABI `register_engine_process` deleted from `app/mod.rs`.** The
  function duplicated `EngineLoader::load_single`'s responsibility
  (manifest → C-ABI `typio_registry_register_engine_process`) but
  existed only because libtypio's `EngineRegistry` was not reachable
  from external Rust callers — `TypioRegistry::inner` is `pub(crate)`.
  With libtypio's new `TypioInstance::registry_rust_mut()` accessor,
  the host now drives registration through the Rust API and the C-ABI
  shim is dead. Its `register_engine_process_round_trip` test was a
  C-ABI smoke test that the EngineLoader integration tests already
  cover more thoroughly.

- **`pw_capture` module deleted (292 lines, never wired).** The
  PipeWire audio-capture port was declared in `lib.rs` but had no
  production callers; only its own unit tests constructed `PwCapture`.
  The `voice` cargo feature, `pipewire` and `libspa` dependencies,
  and `libpipewire-0.3` / `libspa-0.2` system-library requirements are
  gone with it. Voice-engine loading via libtypio's registry still
  works unchanged.

- **Phase 0 spike binary + standalone diagnostic binaries deleted.**
  `src/main.rs` (the package's implicit `typio-host` binary, a "Phase
  0 spike" that only verified Wayland connectivity) and
  `bin/spike-input-method`, `bin/spike-engine-input`,
  `bin/spike-config-watcher`, `bin/check-libtypio`,
  `bin/typio-daemon-stub` (1285 lines total) are removed. Only the
  shipping `typio` binary remains. None were referenced by CI, install
  scripts, integration tests, or docs; their historical context stays
  in the CHANGELOG.

- **`calloop` dependency removed.** Machete-flagged as unused; the
  event loop drives `libc::poll` directly with no `calloop` integration.

- **`panel_coordinator::decide_candidate_flush` deleted.** Despite the
  name it implemented anchor-probe + caret-fallback logic for the
  *positioned-UI* path (the indicator banner), not the candidate panel
  — the candidate panel uses compositor-managed popup positioning and
  the simpler `panel_scheduler::should_flush`. The dead function and
  its test were the last unreconciled stub from an earlier design
  iteration.

- **`text_ui_state::positioned_ui_plan` + `PositionedUiPlan` deleted.**
  Pure decision function superseded by `panel_coordinator`'s
  `Instant`-based inline timeout logic; only its own tests referenced
  it.

### Added

- **Skip redundant preedit Wayland round-trips on candidate navigation.**
  `drain_composition` now consults the previously-stubbed
  `text_ui_state::text_ui_plan_update` and suppresses the
  `set_preedit_string` + `commit` request when the engine reports the
  same preedit text and cursor as the last composition — the canonical
  Up/Down arrow case, where only the highlighted candidate moves. Per
  arrow press this saves one synchronous Wayland round-trip that the
  compositor had to round through the focused text field.

- **Cache candidate-row measurements across panel flushes.**
  `FluxPanel` now memoises `flux_text_measure` results keyed on the
  candidate strings + render scale; both `ensure_candidate_size`
  (sizing) and `draw_candidates` (per-item placement) consult the
  cache. The Up/Down arrow navigation case — same candidates, only the
  selected index moved — now skips the per-candidate measure FFI loop
  entirely on every redraw.

- **Hot-path `eprintln!` migrated to structured `tracing`.** Grab
  create/destroy, Activate/Deactivate, keymap load/events, panel
  hide/skip-hide decisions, focus-out hide, and the watchdog
  stuck-stage warning now emit through `typio.wayland.*`,
  `typio.panel.host`, and `typio.watchdog` targets, controlled by
  `RUST_LOG` like the rest of the daemon. The unconditional
  stderr-write lock is no longer on the per-keystroke path.

- **Lazy candidate snapshot in the panel-update tick.** The event loop
  now reads only cheap scalars (schedule state, selected, composition
  seq, candidate count) every tick and defers the `Vec<String>` clone
  to the rare flush path, eliminating an allocation per Idle tick.

### Added

- **Candidate Panel Behavior explanation doc.** Added
  `docs/explanation/candidate-panel-behavior.md` as the UI-level
  counterpart to `panel-architecture.md` and `frontend-graphics.md`.
  It consolidates the candidate-box lifecycle (hidden → waiting for
  anchor → visible → hidden), the host-managed-selection key
  contract, the anchor generation/probe/caret-fallback path, the
  Retry schedule and watchdog tolerance visible to the user during
  compositor stalls, and the relevant `display.*` config keys — with
  a source-map table pointing at the Rust modules that own each
  responsibility. Wired into `docs/index.md` and cross-linked from
  `panel-architecture.md`.

- **Structured panel diagnostics.** The host now initializes `tracing`
  for the shipping `typio` binary and emits candidate-panel timing as
  structured `typio.panel.timing` events controlled by `RUST_LOG`:
  `info` records slow frames and `trace` records every frame for
  long-session lag investigations. The diagnostic path also adds
  privacy-preserving correlation fields (`composition_seq`, `frame_id`)
  and adjacent targets for queue, engine-key, composition, panel
  scheduler, Wayland I/O, and flux text-cache state.

- **On-screen status indicator (`typio_host::indicator` + `FluxPanel`
  banner).** The transient `<badge> · <engine> · <mode>` popup anchored
  near the caret now actually renders, completing the Wayland-frontend
  phase that ADR-0035 had scoped but left as a stub (`app.rs` carried a
  `TODO: Phase 9` placeholder that discarded the label). Three trigger
  paths are wired, matching ADR-0017/0018: `FirstActivate` (salience +
  3-second acknowledged-recency gates), `Reactivate` (salience only),
  and deliberate change (no gates — covers the Ctrl+Shift chord,
  tray-driven engine/language switches, IPC-driven mutations via
  `typioctl`, and the future `summon_indicator` shortcut). A typed
  `IndicatorConfig` snapshot reads `display.indicator_enabled` and
  `display.indicator_duration_ms` (default 1500 ms, clamped 100–10000)
  once at startup and on reload; the hot path is FFI-free. The
  auto-hide timerfd is armed only when the coordinator actually maps
  the popup, fixing a latent issue where a queued show that later
  flushed through `flush_pending_with_timeout` never armed the timer
  nor updated the recency edge. `FluxPanel::draw_status_banner` and
  `ensure_banner_size` share the candidate panel's Vulkan surface and
  flux text stack per ADR-0017 but use independent layout constants.
  `FocusDriver::tick` now returns the focus transition so the loop can
  layer the indicator on top without re-observing effect state.

- **Tray SNI menu layout + IPC bus wiring (`typio_host::tray_sni`,
  `typio_host::ipc_bus`).** Phase 6 port. The StatusNotifierItem
  `GetLayout` method now serialises the `tray_menu::RegistrySnapshot`
  tree into the dbusmenu `(ia{sv}av)` form, and menu clicks / SNI
  activation gestures are routed through a typed action handler. The
  new `IpcBus` module glues the `UdsServer` to the generic
  `StatusService` using a libtypio-backed `ServiceBackend`; it captures
  `events.subscribe` updates and forwards them to the server. A
  `StateController` listener pushes `engine.changed`,
  `language.changed`, and `runtime.changed` notifications to
  subscribed UDS clients, and updates the tray icon / menu snapshot on
  state changes.

- **Rust input-method session glue (`typio_host::session_glue`).**
  Phase 4 port of the focus-controller pipeline driver. The
  `InputMethodState` now records `activate`/`deactivate`/`done` facts
  for the pure `focus_controller::reduce`/`diff` logic, applies
  surrounding text to the libtypio input context at each `done`, and
  detects the `unavailable` event. The new `FocusDriver` runs once per
  event-loop tick: it derives desired grab/focus state, observes the
  live keyboard grab and keymap-readiness, and applies the minimal
  idempotent effect set in the documented order
  (`discard_composition` → `focus_out` → `destroy_grab` →
  `clear_preedit` → `commit` → `scrub_generation` → `create_grab` →
  `focus_in` → `reactivate`).

  `KeyboardRouter` gained explicit `focus_in`/`focus_out`/`reset`/
  `soft_pause`/`scrub_generation` lifecycle methods so effects can be
  applied at the right time rather than unconditionally at router
  creation. The daemon event loop now calls `ResumeSignal::tick()` each
  iteration and treats a detected suspend/resume gap as a hard boundary
  that forces a full grab teardown and rebuild.

- **Rust candidate panel integration (`typio_host::panel`).** Phase 5
  wiring. The daemon now creates a `FluxPanel` on the existing
  `zwp_input_popup_surface_v2` `wl_surface` during frontend connection,
  marks the panel dirty when the engine publishes a new composition,
  and flushes a redraw via `panel_scheduler::should_flush` in the
  event loop. A transparent `FluxPanel::hide` path clears the popup on
  focus-out / composition discard, and focus-in/reactivate reset the
  cached `text_input_rect` so the next compositor caret update
  repositions the popup. The poll timeout is shortened to the panel
  retry cadence when the scheduler is in `Retry`.

- **Rust keyboard router (`typio_host::keyboard::router`).** Phase 3
  port of the core keyboard-routing pipeline. Creates a libtypio input
  context, routes `zwp_input_method_keyboard_grab_v2` key events to
  `typio_input_context_process_key`, forwards unhandled keys via the
  virtual keyboard, and implements commit/composition callback draining
  so engine output reaches the compositor. Integrates the existing
  `repeat_timer` module so forwarded keys auto-repeat with a default
  delay/interval, and wires the `keyboard_policy` physical-modifier
  tracking into the keysym-to-engine path.

  The new daemon event loop multiplexes the Wayland display fd, the UDS
  IPC fd, and the repeat timer fd in a single `poll()` call.

- **Rust daemon skeleton is now runnable as the primary binary.** The
  new `crates/typio-host/src/app.rs` + `bin/typio.rs` replace the C
  daemon entry point (`src/app.c`, `src/cli.c`, `src/main.c`) for
  development builds. The Rust daemon parses CLI flags (`-c`, `-d`,
  `-E`, `-v`, `--socket`), initializes a `TypioInstance`, loads engines
  from the resolved engine directories, starts the UDS control server,
  connects to the Wayland input-method frontend, and shuts down cleanly
  on `SIGINT`/`SIGTERM`.

  Build-time configuration previously generated by Meson into
  `typio_build_config.h` is now emitted by `crates/typio-host/build.rs`
  and exposed via the `typio_host::build_info` module. Installation of
  the systemd user service, icon theme, and example configs is handled
  by the new `cargo xtask install` command.

  This is an intermediate milestone toward the full C-to-Rust host
  migration; the C daemon in `src/` is still present and can still be
  built via Meson until feature parity is reached.

- **Rust candidate_guard port (`typio_host::candidate_guard`).** Phase 7
  port of the pure parts of `src/wayland/candidate_guard.c` (170 lines
  of C). When an engine publishes a composition with host-managed-
  selection flags set, the host intercepts navigation/selection keys
  before they reach the engine's `process_key`.

  All pure decision logic ported: keysym → [`HostSelKey`] mapping,
  SelKey → [`HostSelCategory`] grouping, [`host_selection_resolve`]
  (target index from current selection + count + key),
  [`host_selection_is_commit`], [`should_consume_key`] (taking the
  two session fields the C version consulted as explicit parameters
  so it works without the session struct).

  12 unit tests covering keysym classification, category grouping,
  commit classification, navigation clamping at list edges, index
  pick out-of-range filtering, the "default intercept arrows when
  candidates exist but no flags are declared" rule, and the flag-gated
  consume decision.

  **Not ported**: `typio_wl_host_selection_try_commit` in C — it needs
  the input context (`session->ctx`) to call `commit_candidate`. The
  pure resolution is in [`host_selection_resolve`]; the actual commit
  is one line at the call site once input-context integration lands.

- **Rust Wayland event loop completion (`typio_host::app`).** Phase 8
  wiring. The Rust event loop now uses the canonical Wayland read
  sequence (`prepare_read_loop` → `poll` → `read_and_dispatch` or cancel)
  and multiplexes the Wayland display fd, UDS IPC fd, repeat timer fd,
  and config watcher fds in one `poll()` call. A `ConfigWatcher` instance
  watches `core.toml`, `platform.toml`, and the `engines/` subdirectory;
  when the debounce timer fires the daemon calls
  `typio_instance_reload_config`, re-syncs the `StateController`, emits a
  `runtime.changed` IPC notification, and refreshes the tray snapshot.

- **Rust Wayland frontend watchdog (`typio_host::watchdog`).** Port of
  `src/wayland/watchdog.c`. A background thread samples loop-stage
  progress at ~1 Hz while armed and kills the process with `SIGKILL` if
  the heartbeat, stage, and stage timestamp stay unchanged in a
  non-restful stage for longer than the stuck threshold. Includes unit
  tests for start/stop, arming/disarming, stall detection, restful-stage
  exemption, and heartbeat prevention.

  Watchdog stage tracking is wired into `run_with_wayland` so each loop
  phase (flush, prepare-read, dispatch-pending, poll, read-events,
  aux-io, panel-update, repeat, config-reload) reports its stage to the
  watchdog and the end-of-tick heartbeat resets to `Idle`.

- **Rust panel coordinator (`typio_host::panel_coordinator`).** Port of
  `src/wayland/panel_coordinator.c`. Tracks the single positioned popup
  surface owner, anchor generation/readiness, caret-rect presence, and
  pending indicator/voice status UI. Implements the anchor probe
  (empty preedit + commit), the anchor timeout deadline, and the caret
  fallback: when a positioned popup times out without a fresh rectangle,
  the coordinator trusts a previously cached caret rect rather than
  dropping the UI.

  The coordinator is owned by `InputMethodState`; `focus_in` and
  `reactivate` reset the anchor generation and send the probe; the
  `text_input_rectangle` event marks the anchor ready; and the event
  loop uses the remaining anchor deadline to bound the `poll()` timeout.

- **Retire C Wayland event loop and watchdog.** Deleted
  `src/wayland/event_loop.c` and `src/wayland/watchdog.c`; the Rust
  event loop and watchdog are now authoritative. Meson compatibility
  stubs (`src/wayland/event_loop_stub.c` and
  `src/wayland/watchdog_stub.c`) keep the legacy C daemon linkable and
  the component-test suite passing while the bilingual migration
  finishes.

- **Cargo test suite + headless daemon integration tests.** Added
  `app.rs` pure-helper tests (CLI parsing, engine registration via the
  C ABI, tray snapshot building, signal flags), `input_method.rs`
  state-helper tests using a test-only frontend constructor that skips
  GPU panel creation, and `tests/typio_daemon.rs` which exercises the
  real `typio` binary headlessly (`--version`, `--help`, `hello`, and
  `daemon.stop`). Documented the cargo workflow in
  `docs/dev/testing.md` and `docs/dev/setup.md`, and added a
  `cargo-test` CI job that builds sibling `libtypio` and `flux` and
  runs `cargo test -p typio-host`.

- **First runnable Rust daemon binary: `typio-daemon-stub`.** Phase 6
  milestone, extended in Phase 7. Wires together the engine_loader +
  uds_server + TIP framing into a minimal but real daemon process.
  typioctl (or any TIP v3 client) can connect to its UDS socket and
  exchange real JSON-RPC frames.

  Methods implemented by the stub:
  - `hello` → real handshake: protocolVersion + daemonVersion + loaded
    engine list
  - `daemon.version` → crate version string
  - `daemon.status` → running flag + socket path + loaded engines
  - `engine.list` → per-engine details (name, display name,
    description, languages, capabilities)
  - `engine.describe` (params: `{"name": "..."}`) → full EngineInfo;
    returns application error code 1 if not loaded, `-32602` if
    `name` param missing
  - `events.subscribe` → wildcard subscription
  - Unknown methods → JSON-RPC `-32601 Method not found` (spec-
    compliant)
  - Known-but-unimplemented methods → `-32603` error with a message
    naming the method, so typioctl shows a useful diagnostic instead
    of a generic "not found"
  - Malformed JSON → `-32600 Invalid Request`

  `--socket PATH` and `--engine-dir PATH` CLI flags override the
  defaults (useful for testing and dev workflows).

  9 integration tests spin up the stub as a child process and verify
  the wire contract via a real `UnixStream` client. Live-verified
  against the real `typio-engine-rime` manifest: returns the full
  EngineInfo (display name "Rime", description, icon name "typio-rime-
  symbolic", languages `["zh"]`, required caps `["preedit",
  "candidates"]`, etc.).

  The daemon does NOT touch Wayland, does NOT route keys, does NOT
  manage a config tree — it's a smoke test for the daemon skeleton,
  proving that the pieces we have ported compose into a runnable
  binary that speaks the real protocol and serves real engine
  metadata.

- **Rust keyboard policy + notifier ports (`typio_host::keyboard_policy`
  + `typio_host::notifier`).** Phase 5 port of the four
  `src/wayland/keyboard/policy/*.c` files (modifiers.c, chords.c,
  repeat_guard.c, tracker.c — 227 lines of C) and
  `src/notify/notifications.{h,c}` (251 lines of C).

  `keyboard_policy` consolidates the four pure-decision files into one
  module: effective-modifier computation, shortcut chord logic,
  repeat gating predicates, per-key tracking state, and keysym
  constants. Introduces the `KeyTrackState` enum (9 variants) and the
  `ShortcutBinding` struct — both used by the eventual keyboard router
  port.

  `notifier` calls the FreeDesktop Notifications D-Bus API via zbus
  (replacing the C version's `sd-bus`/`libsystemd` dependency for
  this codepath). Two-layer API: `send` for immediate delivery,
  `send_coalesced` for per-key rate-limiting via a 16-entry ring
  buffer matching `TYPIO_NOTIFY_RECENT_CAP`.

  21 unit tests: modifier-bit mapping, effective-modifier OR/AND
  logic with owned/unowned generations, repeat cancel transitions,
  chord gating with all/already-triggered/saw-non-modifier cases,
  KeyTrackState name coverage, tracker slice operations, rate-limiter
  ring-buffer eviction + long-key truncation, notification builder
  defaults.

- **Rust UDS server (`typio_host::uds_server`).** Phase 4 port of
  `src/ipc/uds_server.{h,c}` (555 lines of C). Owns a Unix-domain
  listening socket + an internal epoll instance multiplexing all
  accepted client connections. Per-client framing state (length-
  prefixed JSON-RPC), per-client subscription state (for
  `events.subscribe` + server-emitted notifications), and a 1 MiB
  frame-size cap matching the C version.

  The epoll fd is exposed via [`UdsServer::epoll_fd`] for integration
  with any external event loop. The caller installs a request handler
  via `set_handler`; the handler returns a `RequestOutcome` containing
  an optional response and an optional subscription update — this split
  avoids the closure having to call back into `&mut self`.

  7 unit tests including live UDS round-trips: bind, accept, length-
  prefixed framing, handler dispatch, subscription registration via
  `RequestOutcome`, and selective broadcast via `emit`. The C version
  is unchanged and still ships; this is the parallel Rust implementation.

  **Not ported**: `src/ipc/ipc_bus.c` (301 lines of C). That is the
  routing/handler layer that wires UDS requests to TypioInstance +
  TypioStateController. It is heavily coupled to libtypio's C ABI and
  the state-controller machinery — neither of which the Rust host has
  integrated yet. Deferred until enough of the daemon is ported to
  actually serve real method requests.

- **Rust logind resume detector (`typio_host::resume_signal`).** Phase
  3a port of `src/engine/logind/resume.{h,c}` (252 lines of C) and the
  pure decision rules in `src/engine/resume_model.h`. Subscribes to
  logind's `PrepareForSleep` D-Bus signal via `zbus` (no libsystemd
  dependency) on a dedicated worker thread; events are channelled back
  to the caller's thread via `mpsc`. The boottime/monotonic gap
  detector runs per-tick on the caller's side via
  [`ResumeSignal::tick`]. Both detectors deduplicate on a 5-second
  cooldown. 7 unit tests covering the pure gap/cooldown predicates,
  the cooldown dedup behaviour, and the reason-string literals
  (matched against the C version's stable identifiers).

  Introduces `zbus` as the D-Bus library — replacing the C version's
  `sd-bus`/`libsystemd` dependency for this codepath. The same zbus
  pattern will drive the SNI tray port in a later phase.

- **Rust TIP v3 protocol layer (`typio_host::ipc`).** Phase 3b port
  of `src/ipc/tip_protocol.{h,c}` (90 + 38 lines of C) and the JSON
  envelope helpers in `src/ipc/tip_json.{h,c}` (520 lines of
  hand-rolled JSON in C). Replaces the hand-rolled parser/builder with
  `serde_json` and `serde` derives: JSON-RPC 2.0 envelope (Request,
  Response, Notification, Error, Id) round-trips via
  `serde_json::to_string` / `from_str`. Per-method typed `params` /
  `result` structs are intentionally not ported — they will land
  alongside the corresponding handler port (config access, engine
  registry, etc.); the envelope handles untyped `serde_json::Value`s
  meanwhile, exactly what the C version uses.

  19 unit tests: protocol constants match typioctl's wire
  expectations; socket-path resolution under all three env-var
  regimes; round-trip of all three message kinds; standard
  JSON-RPC error codes; a real-world `hello` request/response
  sample verified against typioctl.

- **Rust backoff + keyboard repeat pure-mechanism ports
  (`typio_host::backoff` + `typio_host::repeat_timer`).** Phase 3c
  port of the pure parts of `src/engine/backoff.{h,c}` (43+25 lines)
  and `src/wayland/keyboard/repeat.c`'s timer-arming + modifier-gate
  logic. The keyboard-repeat dispatch (the 130 lines of deep
  xkb_state / focus / candidate-guard coupling in
  `typio_wl_keyboard_dispatch_repeat`) is deliberately NOT ported —
  it needs the keyboard router state machine which hasn't been ported
  yet, and forcing a standalone extraction would produce an awkward
  stub.

  13 unit tests: backoff schedule doubles+clamps correctly,
  should_retry respects the attempt cap, shift-overflow is guarded;
  RepeatTimer starts/stops toggling the armed flag,
  should_repeat_for_modifiers respects Ctrl/Alt/Super suppression,
  interval_from_rate clamps pathological inputs.

- **Rust config_watcher port + calloop spike (`typio_host::config_watcher`
  + `spike-config-watcher` bin).** Phase 2 port of the watch mechanism
  in `src/wayland/runtime_config.c`. Watches the config directory (and
  optionally the engines subdir) via inotify, filters events to
  `core.toml` / `platform.toml`, and debounces reload triggers with a
  one-shot Linux timerfd. Pure mechanism — the frontend side effects
  that the C version mixes in (purge font caches, invalidate panel,
  reload shortcuts, switch voice engine) are intentionally NOT ported;
  the caller receives a typed reload trigger and decides what to do.

  The watcher owns an inotify instance + a timerfd and exposes both raw
  fds for integration with any event loop. The accompanying
  `spike-config-watcher` bin verifies end-to-end: it plugs both fds
  into a real `calloop::EventLoop`, drives the state machine, and
  demonstrates that three burst writes to `core.toml` collapse into a
  single debounced reload (verified live against `/tmp/typio-spike-cfg`).
  Introduces `calloop` as the event-loop foundation for subsequent
  fd-handling subsystem ports (IPC UDS server, PipeWire, sd-bus tray).

  7 unit tests + the live spike. The C version is unchanged and still
  ships; this is the parallel Rust implementation.

- **Rust engine_loader port (`typio_host::engine_loader`).** Phase 1
  port of `src/engine_loader.c` (678 lines of C). Discovers
  `typio-engine-*.toml` manifests on disk, parses them with the `toml`
  crate (the C version rolled its own line-based parser because there is
  no good C TOML library), negotiates host-vs-engine capabilities, and
  registers out-of-process engine backends with libtypio's native Rust
  `EngineRegistry` — bypassing the C ABI entirely. 30 unit tests +
  4 integration tests, the integration tests verifying that every real
  engine manifest shipped by the sibling repos (mozc, rime, sherpa,
  whisper) parses and registers successfully against live libtypio.
  The C version is unchanged and still ships; this is the parallel Rust
  implementation.

- **Rust host crate skeleton (`typio-host`) + Phase 0 wayland spike.**
  Added a cargo workspace at the repo root and `crates/typio-host/` as
  its first member. The spike connects to the live compositor, snapshots
  the global list, and binds `zwp_input_method_manager_v2` and
  `zwp_virtual_keyboard_manager_v1` — proving the cargo + wayland-client
  + wayland-scanner chain works without a hard dependency on the
  `wayland-protocols` crate. Protocol bindings are generated from the
  local XMLs in `protocols/` (same source of truth as the C code's
  wayland-scanner output), with `text-input-unstable-v3.xml` newly
  vendored because input-method-v2's event arg types reference its
  enums. The C daemon is unchanged; meson and cargo coexist during the
  migration.

- **Phase 0.5 libtypio integration spike (`check-libtypio` bin).**
  Added a second bin target that exercises libtypio's native Rust API
  (`core::registry::EngineRegistry`, `core::engine::{EngineType,
  EngineAvailability, EngineError}`) directly — bypassing the C-shaped
  `TypioInstance` / `c_api` layer entirely. This validates the central
  architectural assumption of the migration: the C ABI is purely an
  engine-plugin contract, and the Rust host pays nothing for it. A
  known leak is noted in the spike output — `EngineRegistry::set_instance`
  still takes a `*mut TypioInstance` back-pointer for callbacks, which
  needs replacing with a Rust closure/trait object before the Rust host
  can fully avoid constructing `TypioInstance`.



- **Rust UDS server (`typio_host::uds_server`).** Phase 4 port of
  `src/ipc/uds_server.{h,c}` (555 lines of C). Owns a Unix-domain
  listening socket + an internal epoll instance multiplexing all
  accepted client connections. Per-client framing state (length-
  prefixed JSON-RPC), per-client subscription state (for
  `events.subscribe` + server-emitted notifications), and a 1 MiB
  frame-size cap matching the C version.

  The epoll fd is exposed via [`UdsServer::epoll_fd`] for integration
  with any external event loop. The caller installs a request handler
  via `set_handler`; the handler returns a `RequestOutcome` containing
  an optional response and an optional subscription update — this split
  avoids the closure having to call back into `&mut self`.

  7 unit tests including live UDS round-trips: bind, accept, length-
  prefixed framing, handler dispatch, subscription registration via
  `RequestOutcome`, and selective broadcast via `emit`. The C version
  is unchanged and still ships; this is the parallel Rust implementation.

  **Not ported**: `src/ipc/ipc_bus.c` (301 lines of C). That is the
  routing/handler layer that wires UDS requests to TypioInstance +
  TypioStateController. It is heavily coupled to libtypio's C ABI and
  the state-controller machinery — neither of which the Rust host has
  integrated yet. Deferred until enough of the daemon is ported to
  actually serve real method requests.

- **Rust logind resume detector (`typio_host::resume_signal`).** Phase
  3a port of `src/engine/logind/resume.{h,c}` (252 lines of C) and the
  pure decision rules in `src/engine/resume_model.h`. Subscribes to
  logind's `PrepareForSleep` D-Bus signal via `zbus` (no libsystemd
  dependency) on a dedicated worker thread; events are channelled back
  to the caller's thread via `mpsc`. The boottime/monotonic gap
  detector runs per-tick on the caller's side via
  [`ResumeSignal::tick`]. Both detectors deduplicate on a 5-second
  cooldown. 7 unit tests covering the pure gap/cooldown predicates,
  the cooldown dedup behaviour, and the reason-string literals
  (matched against the C version's stable identifiers).

  Introduces `zbus` as the D-Bus library — replacing the C version's
  `sd-bus`/`libsystemd` dependency for this codepath. The same zbus
  pattern will drive the SNI tray port in a later phase.

- **Rust TIP v3 protocol layer (`typio_host::ipc`).** Phase 3b port
  of `src/ipc/tip_protocol.{h,c}` (90 + 38 lines of C) and the JSON
  envelope helpers in `src/ipc/tip_json.{h,c}` (520 lines of
  hand-rolled JSON in C). Replaces the hand-rolled parser/builder with
  `serde_json` and `serde` derives: JSON-RPC 2.0 envelope (Request,
  Response, Notification, Error, Id) round-trips via
  `serde_json::to_string` / `from_str`. Per-method typed `params` /
  `result` structs are intentionally not ported — they will land
  alongside the corresponding handler port (config access, engine
  registry, etc.); the envelope handles untyped `serde_json::Value`s
  meanwhile, exactly what the C version uses.

  19 unit tests: protocol constants match typioctl's wire
  expectations; socket-path resolution under all three env-var
  regimes; round-trip of all three message kinds; standard
  JSON-RPC error codes; a real-world `hello` request/response
  sample verified against typioctl.

- **Rust backoff + keyboard repeat pure-mechanism ports
  (`typio_host::backoff` + `typio_host::repeat_timer`).** Phase 3c
  port of the pure parts of `src/engine/backoff.{h,c}` (43+25 lines)
  and `src/wayland/keyboard/repeat.c`'s timer-arming + modifier-gate
  logic. The keyboard-repeat dispatch (the 130 lines of deep
  xkb_state / focus / candidate-guard coupling in
  `typio_wl_keyboard_dispatch_repeat`) is deliberately NOT ported —
  it needs the keyboard router state machine which hasn't been ported
  yet, and forcing a standalone extraction would produce an awkward
  stub.

  13 unit tests: backoff schedule doubles+clamps correctly,
  should_retry respects the attempt cap, shift-overflow is guarded;
  RepeatTimer starts/stops toggling the armed flag,
  should_repeat_for_modifiers respects Ctrl/Alt/Super suppression,
  interval_from_rate clamps pathological inputs.

- **Rust config_watcher port + calloop spike (`typio_host::config_watcher`
  + `spike-config-watcher` bin).** Phase 2 port of the watch mechanism
  in `src/wayland/runtime_config.c`. Watches the config directory (and
  optionally the engines subdir) via inotify, filters events to
  `core.toml` / `platform.toml`, and debounces reload triggers with a
  one-shot Linux timerfd. Pure mechanism — the frontend side effects
  that the C version mixes in (purge font caches, invalidate panel,
  reload shortcuts, switch voice engine) are intentionally NOT ported;
  the caller receives a typed reload trigger and decides what to do.

  The watcher owns an inotify instance + a timerfd and exposes both raw
  fds for integration with any event loop. The accompanying
  `spike-config-watcher` bin verifies end-to-end: it plugs both fds
  into a real `calloop::EventLoop`, drives the state machine, and
  demonstrates that three burst writes to `core.toml` collapse into a
  single debounced reload (verified live against `/tmp/typio-spike-cfg`).
  Introduces `calloop` as the event-loop foundation for subsequent
  fd-handling subsystem ports (IPC UDS server, PipeWire, sd-bus tray).

  7 unit tests + the live spike. The C version is unchanged and still
  ships; this is the parallel Rust implementation.

- **Rust engine_loader port (`typio_host::engine_loader`).** Phase 1
  port of `src/engine_loader.c` (678 lines of C). Discovers
  `typio-engine-*.toml` manifests on disk, parses them with the `toml`
  crate (the C version rolled its own line-based parser because there is
  no good C TOML library), negotiates host-vs-engine capabilities, and
  registers out-of-process engine backends with libtypio's native Rust
  `EngineRegistry` — bypassing the C ABI entirely. 30 unit tests +
  4 integration tests, the integration tests verifying that every real
  engine manifest shipped by the sibling repos (mozc, rime, sherpa,
  whisper) parses and registers successfully against live libtypio.
  The C version is unchanged and still ships; this is the parallel Rust
  implementation.

- **Rust host crate skeleton (`typio-host`) + Phase 0 wayland spike.**
  Added a cargo workspace at the repo root and `crates/typio-host/` as
  its first member. The spike connects to the live compositor, snapshots
  the global list, and binds `zwp_input_method_manager_v2` and
  `zwp_virtual_keyboard_manager_v1` — proving the cargo + wayland-client
  + wayland-scanner chain works without a hard dependency on the
  `wayland-protocols` crate. Protocol bindings are generated from the
  local XMLs in `protocols/` (same source of truth as the C code's
  wayland-scanner output), with `text-input-unstable-v3.xml` newly
  vendored because input-method-v2's event arg types reference its
  enums. The C daemon is unchanged; meson and cargo coexist during the
  migration.

- **Phase 0.5 libtypio integration spike (`check-libtypio` bin).**
  Added a second bin target that exercises libtypio's native Rust API
  (`core::registry::EngineRegistry`, `core::engine::{EngineType,
  EngineAvailability, EngineError}`) directly — bypassing the C-shaped
  `TypioInstance` / `c_api` layer entirely. This validates the central
  architectural assumption of the migration: the C ABI is purely an
  engine-plugin contract, and the Rust host pays nothing for it. A
  known leak is noted in the spike output — `EngineRegistry::set_instance`
  still takes a `*mut TypioInstance` back-pointer for callbacks, which
  needs replacing with a Rust closure/trait object before the Rust host
  can fully avoid constructing `TypioInstance`.

### Removed

- **Legacy C host and Meson scaffold.** The root `src/`, root `tests/`,
  Meson project files, generated-header template, and subproject wraps are
  removed. The Rust `typio-host` crate is now the only typio-linux host
  build, test, and install surface; `cargo xtask install` handles package
  staging and installation.

### Fixed

- **Preedit caret always rendered at the right edge.** libtypio already
  publishes the caret byte offset in `TypioComposition.cursor_pos`, but
  the host's `on_composition` callback dropped it on the floor and
  `drain_composition` hardcoded `cursor = preedit.len()` when calling
  `set_preedit_string`. As a result left/right navigation inside a
  composition (e.g. rime's edit mode) never moved the visible caret.
  `PENDING_COMPOSITION` now carries the raw `cursor_pos` from the ABI,
  and `drain_composition` resolves it through the same
  `preedit::resolve_cursor` rule used by `build_plain_preedit`
  (non-negative preserves the value, negative falls back to end-of-text)
  so the compositor finally sees the engine's intended caret position.
  The `typio.engine.composition` trace now also records `cursor_pos`
  for future investigations.

- **Candidate panel froze and the daemon was SIGKILLed by the
  watchdog after prolonged rime paging — four root causes, all
  fixed.** The diagnostic trace evolved across four iterations:

  1. **Per-glyph GPU submit (flux `atlas.c` + `layout.c`).** Every
     glyph cache miss fired a full `vkQueueSubmit2` +
     `vkWaitForFences` cycle inside `flux_vk_upload_to_image` — one
     GPU pipeline stall per new glyph, 40+ stalls per frame for
     Chinese candidates. Fixed by deferring uploads: cache-miss
     blits expand a dirty bounding box via `txt_atlas_mark_dirty`;
     `txt_atlas_flush` batch-uploads the box in a single
     `flux_image_update_region` before each `draw_glyph_run`.

  2. **Atlas full-reset death spiral (flux `atlas.c`).** The 2048×2048
     atlas held ~4200 CJK glyphs at HiDPI scale and was constantly
     full. Every new glyph triggered `atlas_reset`, which re-rasterised
     **all** 4200 cached entries via FreeType (40-55 ms each, 10
     resets per frame = ~470 ms). Fixed by replacing `atlas_reset`
     with `atlas_clear`: O(1) cursor reset + cache invalidation, no
     re-rasterisation. Atlas also enlarged to 4096×4096 (16 MB).

  3. **`vkQueuePresentKHR` blocked the main loop for 15+ s (flux
     `surface.c` + `frame.c`).** Even after the text path was fast,
     the synchronous present call stalled under compositor
     back-pressure, blocking the single-threaded event loop. Fixed
     with a dedicated **present thread**: `flux_frame_present` now
     rotates frame state and enqueues a present request (ring
     buffer + binary-semaphore pool of 4), returning immediately. The
     present thread calls `vkQueuePresentKHR` without holding
     `queue_lock` (Mesa's WSI uses its own internal lock), so the
     main thread's `vkQueueSubmit2` proceeds concurrently. When the
     pool is exhausted (compositor severely behind), frames are
     submitted but not presented — dropped, not blocked.

  4. **Watchdog Present-stage threshold (typio-linux `watchdog.rs`).
     `LoopStage::Present` was added so the watchdog attributes the
     time correctly; with the async present thread it is
     non-restful (the enqueue itself is fast — a stall there is a
     genuine bug). A `before_present` callback lets the caller
     transition the stage before the (now-instant) present call.

- **Watchdog still SIGKILLed the daemon during rapid rime candidate
  paging.** The earlier heartbeat-between-calls fix (see the entry
  below) covered every FFI call *except* the one that actually
  blocks: `vkQueuePresentKHR` inside `flux_frame_present`. Under
  compositor back-pressure the WSI dispatches Wayland events
  synchronously inside the present, and with the swapchain images
  held by the compositor a single present call stalled for >3 s —
  long enough to trip the watchdog's default threshold with no way
  to heartbeat from the same thread. The trace pattern was
  diagnostic: every sub-step (`begin_frame`, `canvas_begin`,
  `text_draw_loop`, `canvas_end`, `frame_submit`) completed in
  <0.2 ms, then the process died inside `frame_present` before its
  timing line was printed. A new `LoopStage::Present` is now set
  immediately before `flux_frame_present` in both
  `FluxPanel::draw_candidates` and `FluxPanel::draw_status_banner`
  (via a `before_present` callback the callers in `App` fill with
  `wd.set_stage(LoopStage::Present)`). The watchdog gained a
  per-stage stuck threshold: `Present` tolerates 15 s
  (`PRESENT_STUCK_MS`) vs the 3 s default, absorbing transient
  present stalls while still catching a genuine deadlock eventually.
  `stuck_threshold_ms()` on `LoopStage` drives the detection so
  future stages can tune their own thresholds.

- **Occasional stuck key after release (the "stuck backspace"
  symptom).** `InputMethodState.pending_key` was a single
  `Option<DecodedKeyEvent>` slot, overwritten by every `Event::Key`
  callback. When the Wayland library delivered two key events in the
  same dispatch batch — most commonly a backspace release immediately
  followed by another key event — the second event overwrote the
  release in the slot, and the event-loop driver (which drained only
  one event per iteration via `take_pending_key()`) never saw the
  release. The repeat timer, armed on the press, kept firing
  `RepeatOutcome::Consumed` for the consumed key forever, long after
  the user had physically released the key. The slot is now a
  `Vec<DecodedKeyEvent>` queue (`pending_keys`) drained in arrival
  order via `take_pending_keys()`; the loop processes every queued
  event per iteration so releases always reach `router.on_release` +
  `timer.stop()`. The regression test in
  `input_method::tests::state_helpers_round_trip` now pushes a press
  and a release and asserts the drain preserves order. The same
  drain pattern was applied to the `spike-engine-input` dev binary.

- **Rapid candidate cycling tripped the PanelUpdate watchdog.** When
  the user held the next-candidate key, the engine emitted a
  composition callback per repeat, each scheduling a panel flush.
  Once the compositor fell behind releasing swapchain images — a
  single `vkQueuePresentKHR` or `vkAcquireNextImageKHR` call inside
  `FluxPanel::draw_candidates` blocked for >3 s — the daemon was
  SIGKILLed by the watchdog, which had no heartbeat inside the
  render call and so could not distinguish "slow but progressing"
  from "hung." `draw_candidates` and `draw_status_banner` now take a
  `&dyn Fn()` heartbeat callback and invoke it between every
  blocking FFI call (begin_frame / canvas_begin / text loop /
  canvas_end / frame_submit / frame_present). `App::run_with_wayland`
  and `App::render_indicator_banner` pass `&|| wd.heartbeat()` and
  also heartbeat between `set_scale`, `ensure_*_size`, and the draw
  call. A genuinely deadlocked FFI call still stops heartbeating and
  the watchdog still fires; only legitimate slow renders are now
  tolerated. The heartbeat is extracted as `wd_ref` before the
  mutable `frontend` borrow so the closure capture is disjoint from
  the panel's `&mut self`. Per-stage timing logs (`draw_candidates:
  begin_frame took X ms`, …) mirror the existing
  `draw_status_banner` instrumentation so any future stall can be
  pinned to the exact FFI call from the stderr trace.

- **First indicator banner killed the daemon at HiDPI scales.** The
  `FluxPanel` swapchain was pre-allocated at 256×128 physical pixels
  to keep the first automatic indicator banner off the
  `flux_surface_resize` path (which does `vkDeviceWaitIdle` + WSI
  swapchain release and trips the 3 s `LoopStage::PanelUpdate`
  watchdog on a fresh daemon). The sizing comment in
  `InputMethodFrontend::connect` only audited the **height** axis —
  and at scale 2 the default Rime indicator label `中 · Rime · 懿拼音`
  needs 280 px physical wide → 320 px after the 64 px grow-only
  quantum, exceeding the 256 px allocation and forcing the very
  resize the pre-allocation was meant to avoid. The panel was
  SIGKILLed on every fresh daemon start under a scale-2 display. The
  pre-allocation is now exposed as `PANEL_PREALLOC_WIDTH` /
  `PANEL_PREALLOC_HEIGHT` (512×128) with the width/height audit
  table for scales 1, 1.5, 2 and 3 documented on the constants, so
  future tuning has both dimensions to reason about instead of
  repeating the height-only oversight. The previous commit 0a91080
  (height quantisation) and this width audit together close the
  first-banner watchdog class.

- **Keyboard shortcuts swallowed during soft-pause.** When the
  keyboard grab was retained across a `deactivate` (soft pause) but no
  text field was active (`state.active == false`), key events from the
  grab were silently dropped — never queued for the engine and never
  forwarded to the virtual keyboard. This made application shortcuts
  (Ctrl+S, Alt+Tab-like chords handled by apps, etc.) stop working
  after defocusing a text field while the daemon held the grab. The
  grab's `Key` event handler now forwards keys directly to the virtual
  keyboard when the text input is not active, so unhandled keys reach
  the focused application throughout the grab's lifetime.

- **Indicator behaviour description contradicted ADR-0018.**
  `docs/explanation/wayland-input-method.md` claimed the indicator
  "stays hidden on `REACTIVATE`", but ADR-0018 explicitly states the
  indicator "re-reveals correctly on reactivation" and the C
  implementation (`focus_effects.c`) actually re-evaluates against the
  salience gate on `Reactivate`. The doc table is updated to reflect
  the three-path model (focus / reactivate / deliberate-change) with
  the correct gate semantics, and the surrounding paragraph no longer
  contradicts the design record.

- **Tray badge rendering was clipped, off-centre, and visually muddy.**
  `icon_badge::render_one` used a fixed `px = size*0.82` font scale and
  `baseline = size*0.78` heuristic tuned for Latin glyphs. CJK glyphs
  (中 / あ) routinely overshoot the font's em box, so the heuristic
  pushed them past the bottom of the 16/22/24px pixmaps and the lower
  strokes were silently cropped. The 8-pass diagonal dark halo then
  collapsed the counter-form (the middle of "中" filled in), leaving
  an unreadable blob. The rasteriser now measures the combined pixel
  bbox of the shaped glyph run, picks the largest scale factor whose
  bbox fits inside the canvas minus a 1px outline halo on every side,
  and shift-centres the bbox both horizontally and vertically. The
  halo uses 8-direction 1px offsets for sizes >= 24 (where counter-
  forms stay open) and a 4-direction 1px-plus-2px-thickened halo
  below 24 (so fine strokes stay distinct). Net effect: 中 / EN / あ
  render completely, centred, and legible at every SNI pixmap size.

- **Tray icon never showed the active language badge at startup.** The
  daemon boot path activated only the first keyboard engine
  (`typio_registry_set_active_keyboard`) and never called
  `typio_registry_restore_language`, so the registry's `active_language`
  stayed `None` even when rime declared `zh` and the user's last session
  was in Chinese. With no active language, `resolve_language_icon`
  fell through to layer 3 and the tray rendered
  `typio-keyboard-symbolic` instead of the expected `中` badge. The
  daemon now calls `typio_registry_restore_language` after engine
  discovery (re-activating the last-used language if still enabled,
  otherwise the first enabled language), and only falls back to the
  first registered keyboard when no languages are declared at all.

- **IPC-driven state changes did not refresh the tray icon.** Mutations
  issued through the UDS control surface (`typioctl language use en`,
  `keyboard.next`, `voice.use`, `config.reload`, `engine.load`, …)
  mutated the registry directly via the C ABI but never signalled the
  daemon core, so the `StateController` snapshot, the tray badge, and
  the tooltip kept showing the previous language/engine until something
  else (a tray menu click, a config-watcher reload) happened to fire a
  `StateRefresh`. `StatusService` now exposes a `state_change_callback`
  wired through `IpcBus::set_state_change_callback`; the daemon core
  installs a callback that pushes `DaemonEvent::StateRefresh`, so the
  main loop re-syncs the controller and tray surfaces on every
  successful mutation. Read-only methods and errored mutations do not
  fire the callback.

- **Auto-repeat for engine-consumed keys (Backspace, etc.).** When an
  active engine consumed a key — e.g. a pinyin engine handling Backspace
  to delete the last preedit character — the repeat timer was explicitly
  stopped and there was no path for repeats to re-enter the engine, so a
  long press only ever produced one keystroke. The router now records
  the consumed key in `Engine` repeat mode, arms the timer the same way
  the forwarded-key path does, and re-dispatches each repeat tick with
  `is_repeat: true` (previously hardcoded `false`) so the engine can
  keep deleting/composing one step per interval. The forwarded-key path
  keeps its existing `Forward` mode behaviour.

- **Compositor repeat-info was ignored.** The grab's `RepeatInfo` event
  was surfaced as a lifecycle callback that no daemon subscriber ever
  consumed, so the host always fell back to the X-server defaults
  (600 ms delay / 30 Hz). The compositor-provided `(rate, delay)` is now
  stored on `InputMethodState` and consulted when arming the timer via
  the new `repeat_timer::resolve_repeat_params` helper. A compositor
  rate of `0` (the protocol signal for "do not repeat") now correctly
  suppresses auto-repeat entirely.

- **Candidate popup layout and clearing.** The flux-backed candidate
  popup now centers text with measured glyph metrics, detaches the
  Wayland buffer when hidden so stale black popup shadows do not remain
  beside the caret, and renders smaller muted number labels before each
  candidate.

- **Virtual-keyboard protocol error 0 (`no_keymap`) on first forwarded
  key.** The grab's `Keymap` event loaded the compositor keymap into
  local xkbcommon state but never forwarded it to the
  `zwp_virtual_keyboard_v1`. As soon as the engine declined a key and
  the host called `forward_key`, the compositor rejected the request
  with `error 0: 'key' sent before keymap` and tore down the
  connection. The grab handler now dups the keymap fd and pushes a
  matching `vk.keymap` request before any `key`/`modifiers` requests
  can be issued, so the unified grab + vk-keymap resource described in
  ADR-0003 actually reaches `Ready`.

- **Runaway auto-repeat after a single key press.** The grab's `Key`
  event handler only queued press events into `pending_key`, so the
  event-loop driver's release branch — which calls `timer.stop()` and
  forwards the release to the focused app — was dead code. The repeat
  timer therefore stayed armed forever and re-sent the last forwarded
  key on every interval. Release events are now queued alongside
  presses, so the timer is stopped and releases reach the virtual
  keyboard as expected.

- **Modifier shortcuts (Ctrl-C, Ctrl-V, …) arrived as bare keys.**
  The grab's `Modifiers` event updated local xkb state but never called
  `vk.modifiers`, so the virtual keyboard always reported an empty
  modifier mask. Forwarded keys reached the focused app without their
  Ctrl/Alt/Shift context. The handler now mirrors the grab's modifier
  mask to the vk on every `Modifiers` event (vk keymap is guaranteed to
  be set by then since the grab sends `Keymap` first).

- **Composition preedit was discarded, leaving only candidates.**
  `on_composition` built the preedit string from `TypioComposition`
  segments but stored only `(candidates, selected)` in
  `PENDING_COMPOSITION` — the preedit was thrown on the floor. To
  compensate, `drain_composition` then used `candidates.first()` as
  the preedit, which produced no inline preedit whenever the engine
  emitted preedit without candidates yet (the common pinyin case
  after a single keystroke). The slot now stores
  `(preedit, candidates, selected)` and `drain_composition` flushes
  the real preedit to the compositor while candidates drive the
  popup independently.

- **Second segfault on Ctrl+C shutdown.** The first drop-order fix
  (`panel` before `state`) was necessary but not sufficient:
  `InputMethodFrontend.conn` (the Wayland `Connection`) was still
  declared before `panel`, so the display socket was closed before
  libflux's teardown finished. The full reorder is now `panel` →
  `state` → `queue` → `conn`, so libflux never touches a closed
  connection.

- **Duplicate engine registration warning from `.installed.toml`
  shadow files.** The Meson build of typio-engine-rime generates both
  `typio-engine-rime.toml` (source paths) and
  `typio-engine-rime.installed.toml` (install paths) in the same
  `build/` directory; the loader loaded both and tripped
  `TypioErrorAlreadyExists`. `is_manifest_filename` now excludes the
  `.installed.toml` variant.

- **Watchdog killed the daemon while cycling rime candidates (ADR-0013
  port).** The Rust `FluxPanel` sized its swapchain to the exact
  candidate-row width and called `flux_surface_resize` on every width
  change. Each resize runs an unbounded `vkDeviceWaitIdle` + swapchain
  rebuild + WSI compositor roundtrips on the single-threaded IME loop;
  under rapid candidate paging (e.g. holding Down) one roundtrip
  exceeded the watchdog's 3 s `PanelUpdate` threshold and the daemon
  was SIGKILLed. The panel now binds `wp_viewporter`, allocates the
  buffer quantised to 64 px grow-only, and crops to the exact content
  rect via `wp_viewport.set_source` / `set_destination`. After a short
  warm-up `flux_surface_resize` is not called again during steady-state
  paging. Compositors without `wp_viewporter` fall back to the
  previous exact-size resize.

### Added

- **Ctrl+Shift engine-switch chord.** The pure
  `chord_should_switch_engine` predicate existed in
  `keyboard_policy` but was never called from the main loop, so the
  standard Linux IME switch shortcut did nothing. `KeyboardRouter`
  now tracks the gesture (`saw_non_modifier`, `already_triggered`)
  and exposes `take_switch_chord_fired`, which `App::run` drains
  after every keypress: when the chord fires it cycles the active
  keyboard (via new `cycle_active_keyboard` helper) and sends
  `DaemonEvent::StateRefresh` so the tray icon and menu update the
  same way they do for a tray-click switch. The default binding is
  Ctrl+Shift (any side, any order).

- **Tray slot never appeared in waybar / KDE / GNOME shell.**
  `Tray::register` passed `org.kde.StatusNotifierItem-{pid}-1` to the
  watcher without first requesting that well-known name on the session
  bus, so the watcher could not resolve the service to our connection
  and no slot appeared. `register` now calls `request_name` before
  `RegisterStatusNotifierItem`.

- **Segfault on Ctrl+C shutdown.** Two independent drop-order bugs:
  (1) `KeyboardRouter::drop` calls `typio_input_context_free` on a
  pointer that `TypioInstance::drop` already freed, because
  `App::shutdown` dropped the instance first and left the router
  dangling. (2) Inside `InputMethodFrontend`, `state` (which owns the
  popup `wl_surface`) was dropped before `panel` (which holds a raw
  pointer to that surface for libflux teardown). Both fixed:
  `App::shutdown` now drops `router` / `frontend` / `state_controller`
  before the instance, and `InputMethodFrontend`'s struct fields were
  reordered so `panel` drops first.

### Changed

- **Daemon event channel replaces ad-hoc `AtomicBool` flags.** Cross-thread
  requests to the main loop (IPC `daemon.stop`, tray menu actions) now flow
  through a single typed `mpsc::Receiver<DaemonEvent>` drained once per
  tick, replacing the previous `SHUTDOWN_REQUESTED` / `RESTART_REQUESTED`
  / `STATE_DIRTY` flag trio. The SIGINT/SIGTERM handler still uses an
  `AtomicBool` (`SHUTDOWN_FROM_SIGNAL`) because `mpsc::Sender::send` is
  not async-signal-safe. As a side effect, switching engine / language /
  voice from the tray menu now correctly refreshes the tray icon,
  tooltip, menu snapshot, and IPC `runtime.changed` subscribers — the
  previous code mutated libtypio directly and never propagated the
  change back to the Rust `StateController`. The exec-restart path in
  `App::finish` now reads `self.saw_restart` (set during drain) instead
  of polling `RESTART_REQUESTED`.

- **Build commands in contributor docs no longer wrap every command in
  a `( cd … && … )` subshell.** `README.md`, `CONTRIBUTING.md`,
  `docs/dev/setup.md`, `docs/dev/testing.md`, and
  `docs/how-to/package-for-distribution.md` now run from the
  `typio-linux` repo root using `cargo --manifest-path ../libtypio/…`
  and `meson compile -C ../../flux/build`. The setup layout diagram
  also now shows `flux` as a sibling of `typio/` (its real location),
  not as a child of it.

- **Wayland input-method source maps in the explanation docs now point
  at Rust files.** `docs/explanation/wayland-input-method.md`,
  `focus-controller.md`, and `input-method-session.md` previously
  listed deleted C paths (`src/wayland/*`, `src/engine/*`, `src/ui/*`).
  The tables now name the `crates/typio-host/src/*.rs` modules that
  own each responsibility after the bilingual migration (ADR-0035).

- **Engine setup examples in the docs now reference the real sibling
  engine repos.** `typio-engine-basic` was renamed to
  `typio-engine-compose` (commit `22fcca1` in that repo) but
  `README.md`, `docs/dev/setup.md`, `docs/how-to/troubleshooting.md`,
  and `docs/how-to/package-for-distribution.md` still told contributors
  to build it. The docs now point at `typio-engine-compose` (Cargo,
  manifest in repo root), `typio-engine-rime` (Meson, manifest in
  `build/`), and `typio-engine-mozc` (Meson, manifest in `build/`),
  with a table mapping each engine to its build system, manifest
  path, and language coverage.

## [0.3.4] - 2026-06-20

### Fixed

- **`-Werror=switch` failure in `ipc_bus.c`.** `TYPIO_STATE_CHANGE_LANGUAGES`
  (added in ADR-0034 alongside the dynamic engine capabilities work) was
  handled by the tray's switch but not by the IPC bus's, so
  `-Dwerror=true` (CI's build job) rejected the build. The case is now
  present with a no-op body documenting the gap: IPC clients that cache
  `language.list` results will be stale until a future `languages.changed`
  topic is added (separate, protocol-bumping work).

- **`-Werror=sign-conversion` failures in `test_menu_model.c`.** Three
  call sites passed `typio_tray_menu_item_get_child_count()` (returns
  `size_t`) straight into `check_int` (takes `long`). Added a
  `check_size` helper mirroring the existing `check_int` / `check_bool`
  pair rather than scattering casts.

### Changed

- **flux dependency pinned to v0.1.0** (first standalone release). Bumped
  `subprojects/flux.wrap` from the dangling `v0.0.8` pin — that tag never
  existed in the flux repo, so the wrap was silently failing and the build
  was resolving to whatever `flux.pc` pkg-config found first. Added an
  explicit `version: '>= 0.1.0'` floor on the `dependency('flux')` lookup
  so a stale system install can no longer mask a broken wrap.

- **flux diagnostics now flow through `typio_log`.** The device log
  callback registered with `flux_device_create` was a no-op that swallowed
  every `FLUX_LOG_*` record, including pipeline-creation warnings,
  `frames_in_flight` clamps, and `flux_canvas_save` overflow reports. It
  now maps the five flux log levels onto the matching `TypioLogLevel`
  values and emits `flux: <msg> (<file>:<line>)` records, so GPU-side
  diagnostics show up in `journalctl --user -u typio` next to the host's
  own logs.

### Fixed

- **Sibling-flux symlink resolved to the wrong path.** The meson helper
  that auto-links `../flux` into `subprojects/flux` for dev checkouts
  computed both the sibling-existence probe and the link target with one
  `..` too few — it looked for `<typio-meta-repo>/flux` instead of
  `<projects>/flux`. The bug was masked because the broken subproject
  lookup fell through to pkg-config and accepted any installed `flux`.
  The new `>= 0.1.0` version floor made the fallthrough reject the stale
  system 0.0.8 and surfaced the symlink bug; both the probe and the link
  target are now computed with the correct nesting depth.

### Removed

- **Dead `src/ui/panel/stub.c` no-op fallback.** The CHANGELOG entry in
  v0.3.x made flux a hard requirement of the Wayland build, but the
  meson `else` branch wiring `stub.c` was left in place. With the new
  version floor the unreachable branch is now an explicit `error()`
  instead of silently compiling a panel that returns `NULL` from every
  entry point. `docs/explanation/frontend-graphics.md` updated to drop
  the stale claim that the stub "proves the upper pipeline compiles
  against an empty backend"; the CPU-only tests under `tests/ui/` are
  the actual proof.

## [0.3.3] - 2026-06-20

### Fixed

- **Candidate-selection lag after long typing sessions.** Four independent
  contributors compounded into progressively worse panel latency over hours
  of mixed-scale CJK typing:

  - **`font_cache` was unbounded and O(N) per lookup.** Every unique
    `(font_path, size, weight)` tuple — multiplied by fractional-scale
    jitter (1.0 / 1.25 / 1.5 / 1.75 / 2.0 …), output hot-plug events, and
    per-codepoint CJK fallback expansion — appended a permanent entry to a
    linearly-scanned array, lengthening the per-keystroke lookup that the
    layout LRU performs on every candidate navigation. The table is now a
    bounded open-addressing hash (`FONT_OBJ_CACHE_CAP = 256`) with LRU
    eviction, so lookup stays O(1) regardless of session length. The
    underlying `FT_Face` (the part that mmaps ~5–17 MB per file) is kept
    alive in a separate face table for the process lifetime, since
    `TypioTextShape` borrows it; only the per-tuple wrapper (`hb_font_t` +
    path string) is evicted.
  - **Fontconfig's internal caches grew monotonically.** Every
    `FcFontSort` cache miss inflated Fontconfig's process-global state
    without bound; `FcFini()` was only called on explicit config reload.
    The font resolver now drains Fontconfig every 256 codepoint misses
    (`FONTCONFIG_PURGE_PERIOD`), a cadence aligned with the per-codepoint
    fallback memo's working set so it fires roughly once per "the memo has
    fully churned" rather than on every lookup.
  - **Glyph atlas reclaim contract mismatch.** The header documented
    "rebuild on 75% load OR packer exhaustion" but the implementation only
    honoured packer exhaustion, so a long session with many small glyphs
    that filled the hash table without saturating the texture never
    reclaimed — probe chains lengthened toward O(n) per glyph. Both
    triggers now fire as documented.
  - **Each cache miss was its own `vkQueueSubmit` + `vkWaitForFences`.**
    After an atlas reclaim emptied the texture, the next frame
    re-rasterised every visible glyph (tens for a 10-row CJK panel) as
    separate GPU round-trips, producing a multi-millisecond hitch on the
    first navigation after each reclaim. Misses within a frame now
    coalesce into a single submit via the new `glyph_atlas_flush()` /
    `glyph_upload_regions()` path, called from `do_present` after the
    canvas is recorded and before the render pass is submitted.

- **Two candidate-snapshot memory leaks.** `typio_wl_session_destroy`
  freed the surrounding `TypioWlSession` struct without clearing the
  `candidate_snapshot` embedded by value in it, leaking the heap-owned
  `candidates` array plus 3×N strings on every reconnect / session
  recreate. The `discard_composition` focus effect reset the engine and
  hid the panel but never cleared the snapshot, leaking the same per
  focus-out / engine-switch. Both paths now route through the shared
  `typio_wl_session_clear_candidate_state()` helper (mirroring
  `on_commit_callback`).

### Added

- **`font_cache` LRU + hash test suite** (`tests/ui/test_font_cache.c`).
  Exercises the cap enforcement, FT_Face sharing across (size, weight)
  variants, stable pointer identity for cache hits, face survival across
  LRU eviction (the use-after-free guard), and clear/reset behaviour.
  Skips with meson exit code 77 when the pinned Inter font path is
  unavailable so the suite still builds on minimal toolchains.

- **Candidate-snapshot lifecycle test suite**
  (`tests/wayland/test_candidate_snapshot.c`). Exercises the
  `typio_wl_session_clear_candidate_state` / `typio_candidate_snapshot_clear`
  paths now shared by `session_destroy`, `discard_composition`,
  `on_commit_callback`, and `on_composition_callback`. Verifies heap strings
  are freed, the helper is idempotent (no double-free across the four call
  sites that can fire in sequence on a focus-out → commit → destroy
  transition), and the candidate-guard scalars are zeroed.

- **Diagnostics for the font / atlas / Fontconfig layer.**
  `TypioTextShaperDiag` and the slow-render `text_shaper_log_diag` trace
  now report: atlas batched-flush count + peak batch size + total regions
  flushed; current FontObj table occupancy (`font_obj_count`/`cap`) + face
  count + cumulative LRU evictions; cumulative Fontconfig purge count.
  These let a slow-render log distinguish steady-state warm-atlas operation
  from a post-reclaim re-warm storm, and a font_cache thrash from a
  Fontconfig cost spike — directly correlating the panel lag with the
  cache layer responsible.

### Changed

- **Snapshot helpers extracted to `src/wayland/candidate_snapshot.{c,h}`.**
  Previously static inside `input_method.c`, the snapshot clear / assign /
  equal helpers now live in their own TU so the free path can be
  unit-tested without linking the Wayland protocol surface. Behaviour is
  unchanged; only location and visibility moved.

## [0.3.2] - 2026-06-19

### Fixed

- **Tray icon blurriness.** The SNI `IconPixmap` channel previously
  shipped only `{22, 44}` px rasters; common tray hosts (Waybar,
  Swaybar, GNOME AppIndicator, KDE Plasma) request 16/22/24/32 px and
  were forced to scale, producing a blurry badge especially on HiDPI /
  fractional-scaled outputs. The ladder is now
  `{16, 22, 24, 32, 44, 48, 64, 96, 128}` so the host can pick a close
  fit at any DPI.
- **Tray badge legibility with a voice engine configured.** The corner
  microphone overlay (`OverlayIconName`) was composited on top of the
  rendered language badge, turning 3-character badges (`Рус`, `الد`)
  into an unreadable blob at typical tray sizes. The overlay is now
  suppressed while a badge is active; the voice presence is still
  advertised in the tooltip and the menu. Badge ⇄ icon transitions
  also emit `NewOverlayIcon` so the host re-queries the corner overlay.

### Added

- **`summon_indicator` shortcut** (default `Ctrl+Super+i`). Actively
  re-shows the on-screen indicator (language · engine · mode) on
  demand, instead of only on focus/engine-change triggers. The
  indicator uses `zwp_input_popup_surface_v2`, so the shortcut only
  fires while a text field is focused — the coordinator drops the
  request silently otherwise. Requires libtypio ≥ 0.4.2.

## [0.3.1] - 2026-06-19

### Fixed

- README no longer mentions the D-Bus status interface (removed in
  ADR-0008) and no longer references the nonexistent `-Denable_status_bus`
  meson option; the systray is correctly described as sd-bus / libsystemd.
- `docs/dev/setup.md` lists `libsystemd` (sd-bus) instead of `dbus-1` as
  the systray prerequisite; dropped `enable_status_bus` from the meson
  options table.
- `docs/reference/stability.md` now reports the current `protocolVersion`
  as `3` (was `2`) and includes `language.*` in the TIP method-surface row.

## [0.3.0] - 2026-06-13

### Added

- **Language-first switching**
  ([ADR-0031](docs/adr/0031-language-first-switching-surface.md), requires
  libtypio >= 0.4). Ctrl+Shift now cycles the enabled language list and
  retargets the keyboard and voice slots together; installs without language
  metadata fall back to keyboard-engine cycling. Engine manifests gain a
  `languages` array key. TIP bumps to protocol v3 with the
  `language.{list,use,next,prev}` methods, `daemon.status.activeLanguage`,
  and the `language.changed` event. Languages with no keyboard engine are
  layout-only: keys pass through raw (e.g. Moroccan Darija on an Arabic
  layout).
- `CONTRIBUTING.md`, `SECURITY.md`, an interface stability reference
  (`docs/reference/stability.md`), and a security-model explanation
  (`docs/explanation/security-model.md`).
- `-Denable_fuzzers=true` builds a libFuzzer harness for the TIP JSON
  parser (`tests/fuzz/fuzz_tip_json.c`, requires clang).

### Fixed

- Configure no longer fails on meson < 1.4 (Ubuntu 24.04 LTS): the C
  standard is spelled `c2x`, which every supported meson and compiler
  accepts. This was breaking every CI run at the configure step.
- `subprojects/libtypio.wrap` pointed at the repository's pre-rename
  location and a moving `main` revision; it now fetches
  `typio-ime/libtypio` pinned to `v0.3.0`.

### Changed

- The build now requires libtypio >= 0.4.0 (pkg-config version floor in
  `meson.build`; the wrap and CI pin follow), the first release with the
  language-first registry API.
- CI builds against a pinned libtypio release tag and adds two jobs: an
  ASan/UBSan test run and a non-blocking canary against libtypio `main`.
  The primary job builds with `-Dwerror=true`.
- Engine manifests now use `protocol = "typio-engine-protocol"` and register
  with libtypio through `typio_registry_register_engine_process`. Engine traffic
  uses the private fd 3 Typio Engine Protocol channel; stdout and stderr are
  reserved for logs.

## [0.2.0] - 2026-06-06

### Changed

- **Engine discovery is now manifest based.** The daemon scans
  `typio-engine-*.toml` manifests, registers engines through
  `typio_registry_register_engine_process`, and starts engine processes for
  engine calls. The daemon no longer loads engine `.so` files in-process.
  Engine packages ship direct engine executables.

- **Engine package paths now match the engine process model.** The system manifest
  directory moved to `<datadir>/typio/engines`, while engine
  executables belong under `<libexecdir>/typio/engines`. Installed manifests
  should point `command` at the absolute engine executable path.

## [0.1.17] - 2026-06-05

### Changed

- **Renamed the project `typio-wayland` → `typio-linux`.** The old name
  framed the display protocol as the whole project and capped its scope;
  this host is the Linux home for Typio, with Wayland as its current (and
  only) frontend. Updated the meson project name, the `--version` output,
  the README (now "Typio for Linux — a Wayland-native input method host",
  noting X11 is not supported and not planned), and every doc reference.
  The installed binary name (`typio`) is unchanged.

- **Renamed the platform config file `wayland.toml` → `platform.toml`.**
  *Breaking, no backward-compat fallback:* rename
  `~/.config/typio/wayland.toml` to `platform.toml`. Paired with the
  platform-independent `core.toml`, the two filenames now self-document
  the original split — portable core config vs host/platform-specific
  config — instead of naming the file after one display protocol.

- **Renamed `src/voice/` → `src/audio/`.** The directory only holds the
  PipeWire audio-capture layer (implementing `TypioAudioSource`); voice
  recognition lives in engine plugins. The PipeWire node
  `typio-voice-capture` is now `typio-audio-capture`. The voice-input
  feature vocabulary (`enable_voice`, `TypioVoiceSession`, …) is
  deliberately unchanged — it names the feature, not the capture layer.

- **All Wayland host code consolidated under `src/wayland/`.**
  `src/frontend/` was a role word that dropped the one defining trait —
  Wayland — already carried by every symbol (`TypioWlFrontend`,
  `TYPIO_WL_FRONTEND_H`), and Wayland handling was split across
  `src/frontend/` and `src/input/wayland/`. `src/input/` had also
  collapsed to a single `policy/` child whose "platform-agnostic"
  framing did not hold: those files are all `typio_wl_*`, consume xkb
  modifier masks, and reach into `TypioWlFrontend`. The moves:
  `src/frontend/` → `src/wayland/`; `src/input/wayland/` →
  `src/wayland/keyboard/` (with `keyboard.c`); `src/input/policy/` →
  `src/wayland/keyboard/policy/`; the now-empty `src/input/` is gone.
  The pure-vs-effectful split survives as `wayland/keyboard/` (I/O
  mechanics) over `wayland/keyboard/policy/` (pure, unit-tested logic).
  Tests mirror the layout under `tests/wayland/`. All `#include`
  directives, `src/meson.build` + `tests/meson.build` source lists and
  `include_directories`, and the `docs/` cross-references were updated.
  Pure relocation (`git mv` + include-path edits); no behaviour change.
  Build is clean and all 18 host tests pass.

### Fixed

- **The SNI tray never registered after the sd-bus migration.** The
  migration registered hand-written vtables for the reserved
  `org.freedesktop.DBus.Properties` and `…Introspectable` interfaces;
  `sd_bus_add_object_vtable` rejects those with `-EINVAL`, and the
  error path destroyed the tray and returned `NULL` from
  `typio_tray_new`, so no `StatusNotifierItem` was ever registered and
  the icon never appeared. Properties are now `SD_BUS_PROPERTY` rows
  with a single `sd_bus_property_get_t` getter; `Properties.Get`/`GetAll`
  and the Introspectable interface are synthesised by sd-bus. The
  hand-written introspection XML and the invalid
  `sd_bus_message_open_container(m, 'v', NULL)` variant code are gone.
  The DBusMenu `GetLayout` / `GetGroupProperties` / `AboutToShow`
  handlers appended their reply to the sealed incoming message
  (`-EPERM`); they now build a proper reply via
  `sd_bus_message_new_method_return`. Verified live against the
  quickshell `StatusNotifierWatcher`: the item registers, `GetAll`
  returns the icon, and the menu layout renders.

## [0.1.16] - 2026-06-05

### Changed

- **`src/platform/monotonic.h` → `src/clock.h`.** The single-header
  `src/platform/` directory was removed; the header now lives at the
  top level of `src/` (reachable via the existing `.` include path).
  Updated all 14 consumer `#include` lines and the cross-reference in
  `docs/adr/0015-candidate-popup-lag-final-fixes.md`.

### Removed

- **`typio_dump_recent_log` and the legacy on-disk ring-buffer dump.**
  Five fatal-exit call sites (VK broken state in `bridge.c`, emergency
  exit in `router.c`, two in `keyboard.c`, watchdog timeout in
  `watchdog.c`) now log the cause and either stop or `SIGKILL` directly.
  `typio_app_finish` no longer dumps the buffer before a normal
  shutdown. The `recent_log_dump_path` field on `TypioApp` and the
  `src/recent_log.h` header are gone. `app.c` no longer needs
  `<dirent.h>`. systemd's journald already captures stderr for
  post-mortem analysis, and the legacy `typio-recent-*.log` file
  sweep that ran at startup is dropped.

### Changed

- **All D-Bus clients migrated from libdbus to sd-bus (libsystemd).**
  The three libdbus surfaces — logind's `PrepareForSleep` subscriber
  in `engine/logind/resume.c`, the desktop-notifications client in
  `notify/notifications.c` (currently not built), and the SNI tray
  host in `tray/{sni,bus}.c` + `tray_internal.h` — now use
  `sd-bus` from `libsystemd`. The SNI tray was the largest change:
  `DBusObjectPathVTable.message_function` (one vtable per path) became
  one `sd_bus_vtable` per `(path, interface)` pair registered with
  `sd_bus_add_object_vtable`; signal subscription went from
  `dbus_bus_add_match` + a global filter to `sd_bus_match_signal`
  returning a per-subscription `sd_bus_slot`; the shared
  `dbus_helpers.h` `a{sv}` dict-entry builders were inlined into
  `sni.c` as four `append_dict_*` helpers. The dependency is
  `dependency('libsystemd')` in `meson.build`; the build macro is
  `HAVE_LIBSYSTEMD` (renamed from `HAVE_LIBDBUS`).

### Removed

- **`src/dbus_helpers.h`.** All callers (the SNI tray only, after
  migration) have inlined the four helpers they need.

- **`-ldbus-1` dependency.** The host now links only `libsystemd` for
  D-Bus access; libdbus is gone from the link line.

## [0.1.15] - 2026-06-04

### Fixed

- **Shortcuts stopped working after committing on Enter.** A focus-out that
  retains the keyboard grab (soft pause, to skip the expensive rebuild on
  re-focus) only zeroed the xkb modifier mask, leaving `physical_modifiers`,
  `saw_blocking_modifier`, and the shortcut arbiter untouched. A modifier held
  at defocus stayed phantom-held — its release is dropped by the routing guard —
  and corrupted the Ctrl+Shift engine-switch chord detection on the next
  activation. `typio_wl_keyboard_pause()` now also scrubs that host-side
  arbitration state.

### Removed

- **`--list` / `-l` CLI option.** Engine inspection now lives in the separate
  `typioctl` client, which queries a running daemon over its UDS socket. The
  in-process `typio_app_list_engines` path and its flag have been removed.

## [0.1.14] - 2026-06-04

### Changed

- **Install `typio` into PATH.** The daemon binary now installs to
  `<prefix>/<bindir>/typio`; the systemd user unit points at that path.
- **Production engine discovery excludes the user lib directory by default.**
  `typio_engine_dirs_build()` now returns CLI override, `TYPIO_ENGINE_DIR`, and
  the compile-time system directory only. Development and test engines must be
  enabled explicitly with `--engine-dir` or `TYPIO_ENGINE_DIR`.

## [0.1.13] - 2026-06-05

### Fixed

- **ABI version validation in plugin loader.** `plugin_loader.c` now resolves
  `typio_engine_abi_version` from each shared object and calls
  `typio_engine_abi_check()` before making any vtable calls. Plugins with
  mismatched ABI are rejected with a clear log message, preventing SIGSEGV
  from struct layout divergence at runtime.

### Changed

- **Engine discovery order: system before user.** `typio_engine_dirs_build()`
  now returns the system directory (`$PREFIX/$LIBDIR/typio/engines`) before the
  user directory (`~/.local/lib/typio/engines`). The full priority order is:
  CLI override → `TYPIO_ENGINE_DIR` env var → system directory → user
  directory. This ensures production engines take precedence over
  development/test builds in the user's home directory.

## [0.1.12] - 2026-06-05

### Changed

- **Deferred engine availability query at init.** `typio_wl_frontend_new` now
  defaults `keyboard_availability` to `TYPIO_ENGINE_PREPARING` instead of
  eagerly calling `typio_registry_get_active_keyboard_availability`. This
  prevents the daemon from crashing if a third-party engine plugin is buggy
  during startup. The push-based availability callback transitions to
  `TYPIO_ENGINE_READY` when the engine finishes warm-up.

## [0.1.11] — 2026-06-04

### Added

- **FT_Face sharing across (size, weight) tuples.** `font_cache.c` now
  maintains a shared face table: each unique font file is mmap'd once
  (one `FT_New_Face` per file). Distinct (size, weight) tuples create
  separate `FontObj` entries with their own `hb_font` and `font_id`, but
  reference the shared `FT_Face`. `font_cache_apply()` sets the face's
  pixel size and variable-font weight before each shaping or rasterisation
  call. Reduces memory usage by ~85 MB for CJK fonts (one 17 MB mmap
  instead of six).

### Changed

- **Input-first event loop scheduling.** Panel flush now runs at the end
  of each iteration, after all input events have been dispatched. If GPU
  work stalls (atlas reclaim, fence timeout), the next iteration still
  processes queued input before attempting another panel render.
- **Glyph upload fence timeout.** `glyph_upload.c` now uses a 100 ms
  timeout for `vkWaitForFences` instead of `UINT64_MAX`. If the GPU is
  stalled (driver hang, memory pressure), the glyph is skipped rather
  than freezing the event loop indefinitely.
- **Atlas reclaim only on packer exhaustion.** `glyph_atlas_reclaim` now
  triggers only when the shelf packer is exhausted (texture full), not
  when the hash table reaches 75% load. With 131072 slots and ~3000
  unique CJK glyphs, the table is well below 75% even after hours of
  use; packer exhaustion is the real signal that the texture needs
  rebuilding.
- **Keyboard grab reuse across focus changes.** `transition_to_inactive`
  now calls `typio_wl_keyboard_pause` (soft reset: release forwarded keys,
  disarm repeat, reset XKB modifier state) instead of destroying the
  keyboard grab. `transition_to_active` reuses the existing grab if it
  survives the deactivate. Eliminates the `xkb_keymap_new_from_string`
  compile (~5–20 ms), the Wayland `grab_keyboard` roundtrip, and the
  `NEEDS_KEYMAP` window that dropped keys between focus events. The full
  rebuild path is retained for resume-from-suspend, watchdog recovery,
  and reconnect paths.

## [0.1.10] — 2026-06-03

### Fixed

- Clear host-side candidate guard state when a commit ends composition, so
  Left/Right after committing no longer resurrect stale candidate lists.
- Gate key routing on `TypioEngineAvailability`: while the active keyboard
  engine is preparing, key presses and releases are consumed instead of being
  forwarded to the application or latched into repeat.

## [0.1.9] — 2026-06-03

### Fixed

- **Candidate Panel scheduling no longer mixes dirty updates with present
  retries.** Replaced the old pending boolean with an explicit `IDLE` /
  `DIRTY` / `RETRY` schedule state. Candidate navigation now only marks the
  latest snapshot dirty; rendering and protocol commits run from the event-loop
  Panel stage, and the 16 ms retry cadence applies only to a focused,
  flushable present retry. (ADR-0023)

## [0.1.8] — 2026-06-03

### Fixed

- **Candidate Panel could stay stale after a present RETRY.** Removed the
  persistent `present_retry` latch that let the event loop skip every future
  Panel flush after one stalled present. Panel updates now return `OK` /
  `RETRY` / `FAIL`, and retry scheduling is driven by the current update
  result rather than durable surface state. (ADR-0022; scheduling later
  formalized by ADR-0023)

### Changed

- **Daemon startup is systemd-user-only.** Removed installed `.desktop`
  launch/autostart entries; packagers should enable `typio.service` so the
  daemon has one supervised process, restart policy, duplicate-start
  protection, and journal log stream. (ADR-0021)

## [0.1.7] — 2026-06-02

### Fixed

- **Candidate panel went blank/stale after extended CJK input.** The glyph atlas
  shelf packer only ever advanced and the old hash-only compaction explicitly
  abandoned texture space, so once the 2048² image saturated (a few thousand
  distinct glyphs — routine for a CJK IME) new glyphs never packed again and
  rendered blank permanently. ADR-0019's root cause was inverted: the texture
  fills long before the hash table reaches its 75 % threshold, so compaction
  rarely ran and never reclaimed the binding resource. Replaced it with
  `glyph_atlas_reclaim()`, a wholesale atlas rebuild (texture + hash table +
  packer + counts) triggered on 75 % hash load **or** packer exhaustion; the
  next draw re-rasterises the visible page lazily. (ADR-0020, supersedes ADR-0019)
- **Uncached fallback-font resolution.** The per-codepoint `FcFontSort` (over
  every installed font) ran on every layout re-creation under LRU churn; the
  coverage-keyed cache built to prevent this was never wired in. Added a
  per-`(codepoint, weight)` resolution memo and removed the dead
  `fallback_cache` module. (ADR-0020)

### Changed

- **Glyph/font layer modularized.** Split the 1600-line `text_shaper.c` (~380
  now) into `glyph_upload`, `glyph_atlas`, `font_cache`, and `font_resolve`,
  each header documenting its Bound/Evict/Reclaim/Observe contract. (ADR-0020)

### Added

- **Glyph-layer diagnostics.** `typio_text_shaper_log_diag()` /
  `typio_text_shaper_get_diag()` expose atlas fill, shelf height, cumulative
  rebuilds, glyphs rasterised, and fallback memo hit/miss; wired into the panel
  slow-render path so a stall logs glyph-layer state inline. (ADR-0020)

## [0.1.6] — 2026-06-02

### Fixed

- **Panel UI lag after extended CJK input sessions.** The glyph atlas hash table
  accumulated dead entries as LRU-evicted layouts' glyphs were never removed,
  degrading lookup from O(1) to O(n) via linear-probe chains. Added automatic
  hash-table compaction (triggered at 75 % load) that rebuilds the table with
  only live entries — pure CPU work (~100 μs), no GPU involvement.
  `GLYPH_SLOT_CAP` increased 4× (32 K → 128 K) to delay first compaction.
  (ADR-0019)

## [0.1.5] — 2026-06-02

### Changed

- **Qualified ADR-0012 references as libtypio ADR.** The CHANGELOG and source
  code comments now prefix "ADR-0012" with "libtypio" to avoid confusion with
  typio-linux's own ADR-0012 (shared glyph atlas). Fixed digit key range
  from "1–9" to "0–9" in historical entries.

## [0.1.4] — 2026-06-02

### Added

- **`INDEX_0` host-managed selection key.** Digit `0` now selects the 10th
  candidate (index 9). Added `TYPIO_WL_HOST_SEL_COMMIT_INDEX_0` enum value
  and corresponding keysym mapping, resolve logic, and commit detection in
  `candidate_guard.c`.

## [0.1.3] — 2026-06-02

### Added

- **`COMMIT_RAW` host-managed selection action (libtypio ADR-0013).** Enter/KP_Enter
  is now classified separately from Space. When the engine sets the
  `TYPIO_HOST_SEL_COMMIT_RAW` flag, the host commits the raw preedit text
  instead of the selected candidate. `router.c` gains raw-commit logic using
  `typio_wl_build_plain_preedit` + `typio_input_context_commit`.

## [0.1.2] — 2026-06-02

### Fixed

- **Host-managed candidate selection keys now actually work.** `router.c`
  previously intercepted navigation/commit/index-pick keys (consuming them
  so they never reached the engine or the application) but forgot to act on
  them. Added `key_route_handle_host_selection` which updates the local
  selected index and re-renders the panel for arrow keys, and calls
  `typio_wl_host_selection_try_commit` for Space/Enter/digit keys.

## [0.1.1] — 2026-06-02

### Changed

- **`candidate_guard` now respects per-capability flags (libtypio ADR-0013).**
  `typio_wl_candidate_guard_should_consume` classifies each keysym into
  Navigate / Commit / IndexPick categories and checks the corresponding
  bit in `session->last_host_managed_selection` instead of the old coarse
  `bool`. This lets engines retain control over digits and space while
  still delegating arrow-key navigation and enter/space commit to the host.
- `last_host_managed_selection` field on `TypioWlSession` widened from
  `bool` to `uint32_t`.

## [0.1.0] — 2026-06-02

### Added

- **Host-managed candidate selection (libtypio ADR-0012).** `candidate_guard.c`
  intercepts Up/Down/Left/Right, digit keys 0–9, Space, and Enter when
  `host_managed_selection = true`. The host maintains the selected index
  and commits via `typio_input_context_commit_candidate`.
- **Profile fields in IPC payload.** `engine.statusChanged` now includes
  `profileId` and `profileLabel` alongside mode fields.

### Removed

- **Engagement-based routing.** The host no longer bypasses the engine
  based on `engagement`. `key_route_should_forward_basic_text` and
  `TRACK_BASIC_PASSTHROUGH` are deleted; all keys flow to the active
  engine's `process_key`.
- **Old status API references.** All surfaces updated from
  `TypioKeyboardEngineStatus` to `TypioKeyboardEngineMode`.

### Changed

- **IPC payload shape.** `engine.statusChanged` removes `engagement`;
  adds `profileId` and `profileLabel`.
- **Tray tooltip and indicator logic.** No longer engagement-aware;
  derives display purely from mode metadata.

## [0.0.9] — 2026-06-01

### Added

- Add `engine.load`, `engine.unload`, and `engine.reload` IPC methods for
  runtime engine hot-reload. `engine.reload` accepts an optional `path` param
  for explicit-path loading (development workflow) or rescans engine_dirs when
  omitted (production). New plugin_loader API: `typio_plugin_load_single()`,
  `typio_plugin_unload()`, `typio_plugin_reload()`.

### Fixed

- Fix stale preedit after engine switch via Ctrl+Shift. The arbiter now clears
  the old engine's composition, the compositor-facing preedit, and the candidate
  panel before switching engines. A safety net in `typio_on_engine_change` ensures
  the same cleanup runs for any engine switch path (tray menu, IPC, etc.),
  preventing underlined text from lingering when the new engine does not recognize
  the previous composition state.

## [0.0.8] — 2026-06-01

### Fixed
- Make Panel UI ownership explicit so indicator auto-hide can no longer hide candidate UI after typing starts. Candidate, indicator, and voice status requests now arbitrate through one positioned UI owner and one anchor-readiness model, with a default anchor probe for browser cursor placement. (ADR-0017)
- Fix CJK and symbol rendering in the candidate panel. The text shaper now performs per-glyph font fallback via `FT_Get_Char_Index` when the primary font produces .notdef glyphs, resolving each missing codepoint against Fontconfig-sorted candidates. Up to 4 fallback fonts per text run are cached and reused. (ADR-0016)
- Fix supplementary-plane characters (emoji, rare CJK) rendering as tofu. Font loading now selects a format-12 charmap when available, enabling correct lookup of codepoints above U+FFFF. (ADR-0016)
- Fix primary font resolving to Latin-only variant when a CJK variant of the same family exists. `match_font_file` now verifies CJK coverage and retries with a charset constraint if needed. (ADR-0016)

### Added
- Add project glossary (`docs/reference/glossary.md`) with canonical term definitions and vocabulary replacement table.
- Add writing conventions, required docs inventory, review process, ADR workflow, and cross-reference rules to the documentation style guide.
- Rename `panel-ontology.md` to `panel-architecture.md` and consolidate duplicated term definitions into the glossary.

## [0.0.7] — 2026-05-31

### Added
- Add voice push-to-talk (PTT) support via PipeWire capture and sherpa-onnx engine integration.
- Add `voice_ptt` shortcut (default Super+V) and voice session lifecycle (recording → inference → commit).
- Add `typio-engine-sherpa` plugin option to meson for building the sherpa-onnx voice engine.
- Add runtime config reload for voice engine changes without restart.
- Add `engines.sherpa-onnx.model` config key to `core.toml.example` with upstream model directory name.

### Fixed
- Fix voice session double-free: result text was freed by both libtypio `fire_event` and host callback.
- Fix `typio_free_string` used instead of `free()` for Rust-allocated voice result text in host callback.
- Fix tray status icon logic to avoid carrying stale dynamic icons across engine switches.
- Fix plugin loader to correctly handle engine discovery paths.
- Fix controller state handling for voice PTT key tracking.

### Changed
- Refactor app initialization to streamline engine loading and voice session setup.
- Rename meson build options for consistency.
- Unify and refresh configuration, setup, and troubleshooting documentation.
- Update `core.toml.example` with voice engine and sherpa-onnx model configuration.

## [0.0.6] — 2026-05-30

### Added
- Support two-axis engine-status ABI (`active` + `enabled`) and expose `delete_surrounding` capability to plugins.
- Restore per-app profile directory for isolated state when running multiple instances.

### Fixed
- Fix panel font-cache use-after-free that caused CJK glyphs to blank over time.
- Fix tray status icon logic to avoid carrying stale dynamic icons across engine switches.

### Changed
- Rename all internal `typiod` identifiers to `typio` (types, functions, header guards, build variables).
- Refresh developer documentation for engine discovery, memory budgets, and panel vocabulary.

## [0.0.5] — 2026-05-30

### Fixed

- **Key releases now reach the engine (Rime schema switching on Shift,
  etc.).** The keyboard router only ever forwarded key presses to
  `typio_input_context_process_key`; release events were hard-stopped
  in both the main loop (`app.rs` only dispatched when `key.state == 1`)
  and the router (`dispatch_key` early-returned for releases), and the
  ABI event type was hardcoded to `TypioEventKeyPress`. Engines that
  detect a lone-modifier gesture on release — most notably Rime's
  `ascii_composer.switch_key.Shift_L/Shift_R` used for schema/ASCII
  toggling — could never complete the gesture. The router now forwards
  releases with `TypioEventKeyRelease`, and the main loop follows the
  same consume/forward contract as presses (drain on consume, otherwise
  forward to the virtual keyboard). The Ctrl+Shift engine-switch chord
  already suppresses its modifier presses from the engine; the matching
  releases are now suppressed symmetrically via a new
  `engine_tracked_mods` bitfield so the engine never observes an
  unpaired release.


## [0.0.4] — 2026-05-29

### Fixed

- **First indicator banner no longer trips the watchdog at daemon
  startup.** `ensure_banner_size` and `ensure_candidate_size` shared
  an asymmetric grow-only policy: the swapchain width was quantised
  to 64 px and never shrunk (ADR-0013), but the height was exact-
  matched against `phys_height`. The pre-allocated 256×64 swapchain
  from `InputMethodFrontend::connect` covered a 40 px banner on the
  width axis (cropped via `wp_viewport`) but triggered a height
  resize from 64 → 40 px on the very first banner. `flux_surface_resize`
  does `vkDeviceWaitIdle` + swapchain recreate, which blocks on the
  compositor's swapchain-image release; on a fresh daemon the
  compositor has nothing to release yet, and the wait pushed the
  panel-flush stage past the 3 s watchdog, killing the process.
  Height is now quantised to 32 px and grow-only, matching the width
  path; the shared resize+viewport-crop logic lives in a single
  `FluxPanel::apply_grow_only_size` helper so the two callers cannot
  drift apart again.


## [0.0.3] — 2026-05-29

### Fixed
- Make `flux` a required dependency when Wayland is enabled, preventing silent fallback to a no-op popup stub.
- Explicitly link `libvulkan` to resolve `vkCreateWaylandSurfaceKHR` undefined reference at link time.

## [0.0.2] — 2026-05-29

### Fixed
- Use `get_option('sysconfdir')` instead of hard-coded `prefix / 'etc'` for autostart desktop file install path.

## [0.0.1] — 2026-05-29

### Added
- Initial project structure.
