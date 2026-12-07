---
id: ADR-0067
title: "Optics v0.0.101 adoption boundary and orthogonal crate dependencies"
status: accepted
date: 2026-12-06
superseded_by: null
scope: architecture
negative_knowledge: true
---

# ADR-0067: Optics v0.0.101 adoption boundary and orthogonal crate dependencies

- **Status**: Accepted
- **Date**: 2026-12-06
- **Scope**: architecture
- **Deciders**: Typio maintainers
- **Related RFC**: None
- **Amends**: [ADR-0065](0065-optics-v0.0.82-adoption-boundary.md),
  [ADR-0066](0066-optics-v0.0.83-adoption-boundary.md)

---

## Context

Typio pinned Optics `v0.0.86` through the single `optics` facade crate
(ADR-0065, ADR-0066). Between `v0.0.86` and `v0.0.101` Optics made several
breaking changes, and it kept no compatibility shims for any of them:

- **The facade is retired (`v0.0.91`, Optics ADR-0176).** `crates/optics` no
  longer exists. Consumers depend directly on the orthogonal crate for each
  layer (`optics-gfx`, `optics-text`, `optics-ui`, `optics-window`,
  `optics-app`). Upper crates re-export their public dependencies
  (`optics_app::{gfx, ui, window}`), and each crate forwards a `static`
  feature down its own `-sys` graph.
- **`svg`, `scene` and `material` are removed (`v0.0.88`).** Their libraries,
  crates, Meson options and `OPTICS_SVG_BUILD_DIR` discovery variable are gone.
- **Corner radii are per-corner (`v0.0.89`).** `optics_gfx_geom_rrect_data` is
  `{ rect, radii: optics_gfx_corner_radii, curvature }`; the scalar `radius`
  field is gone.
- **The immediate-mode Rust API is builder-based.** The `LayoutOpts`-taking
  `column_ex` / `row_ex` variants, `label_sized`, `textfield_ex` and
  `button_subtle` are gone. Their replacements are `column()` / `row()` /
  `scroll_area()` builders, `text()`, `field()`, `action().icon().subtle()`,
  and the `Nav` and `ToastQueue` patterns.
- **The runtime inspector is replaced by in-process DevTools (`v0.0.96`,
  Optics ADR-0195).** `Config::inspector()` is gone. Its replacement is
  `Config::devtools(DevtoolsMode)`, which is compiled out of release Optics
  builds.
- **The native build toolchain changed (`v0.0.83`–`v0.0.98`, Optics
  ADR-0197).** Building Optics now needs Meson 1.8+, a C23 compiler with
  `#embed` (GCC 15+ or Clang 19+), and the `optics-sc` shader pipeline, which
  runs `slangc` and `spirv-val` at build time. `glslangValidator` is no longer
  used. None of these is a runtime dependency.
- **Static archives are emitted once per link (`v0.0.101`).** On pkgconf 1.8
  hosts, `v0.0.100` failed static Rust links with a duplicated
  `static:-bundle=optics_gfx`.

## Decision

1. **Move the pin atomically to Optics `v0.0.101`.** Declare `optics-gfx`,
   `optics-text` and `optics-app` in `[workspace.dependencies]` at tag
   `v0.0.101`, each with `features = ["static"]`. Move CI `OPTICS_PINNED_REF`
   to `a5c523da231a22a71c431514585df1b8eb08bf74`, and regenerate the canonical
   `Cargo.lock` when the change is promoted to `main`.
2. **Depend on the layer you use.** The daemon and host platform take
   `optics-gfx` and `optics-text` and reach raw FFI through
   `optics_gfx::sys` / `optics_text::sys`. The settings application takes
   `optics-app` alone and reaches the UI layer through `optics_app::ui`. No
   member crate names an Optics `-sys` crate.
3. **Drop every retired surface.** That means the `svg` entries in the rpath
   probe (`crates/optics-rpaths.rs`), the `svg` / `scene` / `material` names in
   the CI `NEEDED` gate, the scalar rrect radius, the `*_ex` layout calls, and
   `Config::inspector()`.
4. **Expose DevTools as `DevtoolsMode::Env`.** DevTools are inert unless
   `OPTICS_DEVTOOLS` is set. Optics already compiles them out of release
   libraries, so Typio keeps no `cfg!(debug_assertions)` gate of its own.
5. **Provision CI the way Optics's own CI does.** One composite action,
   `.github/actions/build-optics`, installs Meson 1.8+ from PyPI, `clang-19`
   (exported as `CC`), `spirv-tools`, FriBidi and `libsystemd`, plus Slang
   2026.21 from a SHA-256-verified release archive. It then builds the pinned
   tree and exports `OPTICS_BUILD_DIR` / `OPTICS_SOURCE_DIR`. Every job that
   needs Optics uses it, so the toolchain is declared in one place.
6. **Enter the settings app through `Application::run`.** Typio registers no
   lifecycle hooks, and `Application::builder` exists only for hooks.

## Rationale

The facade's removal is not optional, because no released tag after `v0.0.90`
contains it. Declaring the three crates in `[workspace.dependencies]` keeps
the property that `[INV-WKS-06]` actually protects: one tag, declared once,
inherited by every member. A `features = ["static"]` on each crate replaces
the single facade feature. Cargo's feature unification still yields one link
mode per build, and Optics enforces that mechanically.

## Invariants & Behavioral Boundaries

- **`[INV-WKS-06]` is amended, not replaced.** Optics Rust bindings resolve
  through the orthogonal `optics-*` crates declared once in
  `[workspace.dependencies]` from one tagged release.
  `scripts/check-optics-pin.sh`, run first in CI's lint job, fails unless
  exactly three tagged Optics dependencies share one tag and CI's
  `OPTICS_PINNED_REF` is the commit that tag resolves to upstream.
- **Static release binaries carry no Optics `DT_NEEDED` or rpath** (ADR-0066,
  unchanged). The CI gate now checks `liboptics_{gfx,ui,text,window,app}`.
- **`[INV-PANEL-13]` and `[INV-PANEL-14]` are unchanged.** The Panel still
  draws a transparent-cleared CPU canvas pass into `wl_shm`. Only the rrect
  descriptor shape changed.

## Rejected Alternatives & Negative Knowledge

- **Keep provisioning Optics inline in each CI job with distribution
  packages.** Rejected: ubuntu-24.04 ships Meson 1.3, GCC 13 without
  `#embed`, and no `slangc`, so the three duplicated steps were already
  unbuildable. Optics's own `v0.0.101` CI fails the same way for lack of
  `spirv-val`, which is why the action installs `spirv-tools` explicitly.
- **Stay on `v0.0.90` to keep the facade.** Rejected: that freezes Typio
  before the per-corner radii, DevTools and static-link fixes, and every later
  pin move would pay the same migration anyway.
- **Declare `optics-ui` / `optics-window` directly in `typio-settings`.**
  Rejected: `optics-app` re-exports both at the matching version. A second
  declaration is a second place for the tag to drift.
- **Port the Panel to the safe `optics_gfx::Canvas` / `optics_text::Text`
  wrappers.** Rejected for now. `Text::measure_only()` would serve the
  device-less text context, but the canvas side cannot express the Panel's
  contract: `CanvasPassOptions` always sends `clear_extent: false`, while
  every Panel pass declares `clear_extent: true` to state that the whole
  transparent-cleared extent is new (`[INV-PANEL-14]`). `Canvas::read_pixels`
  also copies the whole framebuffer into a fresh `Vec` on every call, whereas
  the keystroke-latency path borrows `optics_gfx_canvas_cpu_pixels` and
  byte-swaps it straight into `wl_shm`. The raw `sys` path is a supported
  surface, not a deprecated one. Revisit when the safe pass options can set
  `clear_extent` and expose a borrowed CPU pixel view.
- **Bind the `static inline` helpers (`optics_gfx_corner_radii_uniform`,
  `optics_gfx_canvas_fill_rrect`).** Rejected: bindgen does not emit `static
  inline` functions, and wrapping them would require a C shim in Typio.
- **Keep `cfg!(debug_assertions)` around DevTools.** Rejected: Optics gates
  DevTools at its own compile time, and `Env` mode is opt-in at run time, so a
  second gate only hides DevTools from a debug Typio linked against a
  DevTools-enabled Optics.

## Consequences

- **Positive**: Typio no longer references any Optics surface that upstream
  retired, and each binary's dependency list states which layers it uses.
- **Positive**: The settings app picks up Optics's accessible navigation
  announcements, status badges and toasts instead of hand-rolled equivalents.
- **Negative & trade-offs**: A pin move now edits three tags instead of one.
  `scripts/check-optics-pin.sh` catches a partial edit or a stale CI ref.
- **Operational**: Promotion to `main` regenerates `Cargo.lock` against tag
  `v0.0.101` and verifies `cargo check --locked --workspace`.

## Links

- Optics ADR-0176 (facade retirement), ADR-0195 (DevTools), CHANGELOG
  `0.0.88`–`0.0.101`.
- Amends [ADR-0065](0065-optics-v0.0.82-adoption-boundary.md) and
  [ADR-0066](0066-optics-v0.0.83-adoption-boundary.md).
- Living blueprints: [Workspace Topology](../architecture/workspace-topology.md)
  and [Panel Rendering](../architecture/panel-rendering.md).
