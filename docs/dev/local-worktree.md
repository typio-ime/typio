# Local Worktree

This guide defines how to develop and integrate Typio against a local sibling
**Optics** checkout. To keep canonical builds isolated from local overrides,
the workflow uses a linked Git worktree: the primary worktree (`main`) stays
canonical and statically linked for production and CI, while the linked
worktree (`local`) patches the sibling Optics crates and links shared libraries
for fast iteration.

## Architecture and Invariants

| Concern | Primary worktree (`main`) | Development worktree (`local`) |
|---|---|---|
| Directory | `../typio/` | `../typio-local/` |
| Branch | `main` | `local` |
| `Cargo.toml` | Identical across both branches (`optics-*` crates with `features = ["static"]`) | Same |
| Rust bindings | Tagged `optics-gfx` / `optics-text` / `optics-app` from Git | Sibling `../optics/crates/optics-*` via `[patch]` |
| `Cargo.lock` | Canonical, tagged, committed | Worktree-local, never committed |
| Cargo config | `.cargo/config.toml` absent | Copied from [.cargo/optics-local.toml](../../.cargo/optics-local.toml) |
| Native linkage | Static `liboptics_*.a` archives (default `static` feature) | Shared `../optics/build/` via `[env] OPTICS_DYNAMIC = "1"` + `-rpath` |
| Target cache | Primary `target/` | Worktree-local `target/` |

### Core Invariants

1. **Identical Manifests, Worktree-Local Overrides**: `main` and `local` never
   diverge on `Cargo.toml` link settings. `Cargo.toml` enables
   `features = ["static"]` on each `optics-*` crate so canonical and production
   builds embed Optics archives by default; only `typio-local`'s untracked
   `.cargo/config.toml` overrides the mode with `OPTICS_DYNAMIC = "1"`.
2. **Optics Upstream First**: `main` must depend solely on an immutable,
   publicly tagged Optics release — never on local or uncommitted Optics state.
3. **Always-Buildable Main**: Every commit on `main` must build independently
   with `cargo check --locked --workspace`. Feature code, the Optics tag bump
   in `Cargo.toml`, and the canonical `Cargo.lock` land together in one atomic
   squash commit.
4. **Target Directory Isolation**: Keep separate `target/` directories per
   worktree; do not share `CARGO_TARGET_DIR` across canonical and patched trees.

## Workspace Setup

Place the repositories under a common parent directory:

```text
projects/
├── typio/        # Primary worktree on main (canonical, static Optics)
├── typio-local/  # Linked worktree on local (local patch, dynamic Optics)
└── optics/       # Sibling Optics checkout
```

1. **Create the linked worktree** from `projects/typio/`:
   ```bash
   git worktree add -b local ../typio-local main
   ```
2. **Enable local Optics mode and hooks** inside `projects/typio-local/`:
   ```bash
   cd ../typio-local
   cp .cargo/optics-local.toml .cargo/config.toml
   git config core.hooksPath .githooks
   ```
   [.cargo/optics-local.toml](../../.cargo/optics-local.toml) patches
   `optics-gfx`, `optics-text`, and `optics-app` to `../optics/crates/*`
   (whose path deps resolve the remaining `optics-*` crates) and sets `OPTICS_BUILD_DIR`, `OPTICS_SOURCE_DIR`, and
   `OPTICS_DYNAMIC = "1"` so local builds link `liboptics_*.so` from
   `../optics/build` via `-Wl,-rpath`.
3. **Build Optics and resolve the local graph**:
   ```bash
   meson setup ../optics/build ../optics -Dtests=false --buildtype=debugoptimized  # first time only
   meson compile -C ../optics/build
   cargo check -p typio-daemon
   cargo tree -i optics-gfx   # confirm path points to ../optics/crates/optics-gfx
   ```

## Daily Development (`typio-local`)

Run all day-to-day commands inside `projects/typio-local/`:

```bash
# Recompile Optics after C or shader edits (zero Rust relink when headers are unchanged):
meson compile -C ../optics/build

# Build and test Typio against the shared libraries in ../optics/build:
cargo check -p typio-daemon
cargo test --workspace

# Verify the production static closure inside typio-local on demand:
OPTICS_DYNAMIC=0 cargo build -p typio-daemon --bin typio
```

Do not run concurrent Meson/Ninja builds against `../optics/build` from
multiple terminals.

Leave the locally patched `Cargo.lock` unstaged when committing on `local`. Never
bypass the hook with `--no-verify` — `.githooks/pre-commit` is strictly
read-only and refuses commits that stage `Cargo.lock` or `.cargo/config.toml`
so local overrides never pollute commits, rebases, or squash merges.

## Feature-Level Atomic Promotion to `main`

`local` holds fine-grained WIP commits built against local Optics; `main` holds
curated, individually buildable atomic commits. Never fast-forward `main` onto
`local`.

### 1. Publish the Optics Tag First

In `projects/optics/`:

```bash
cd ../optics
git checkout main && git pull --ff-only
git tag -v vX.Y.Z || git tag -a vX.Y.Z -m "vX.Y.Z"
git push origin vX.Y.Z
meson compile -C build
```

### 2. Squash, Re-pin, Verify, and Commit on `main`

In `projects/typio/` (primary worktree, no `.cargo/config.toml`):

```bash
cd ../typio
git pull --ff-only

# Squash dev changes into the staging area (do not commit yet):
git merge --squash local

# Update all three Optics tags in Cargo.toml (`optics-gfx`, `optics-text`,
# `optics-app`) to vX.Y.Z and confirm they agree:
scripts/optics-release-ref.sh   # prints vX.Y.Z or fails on a partial edit

# Point CI at the same release commit, then verify tags and pin agree:
sed -i "s/^  OPTICS_PINNED_REF: .*/  OPTICS_PINNED_REF: $(git -C ../optics rev-list -n1 vX.Y.Z)/" \
  .github/workflows/ci.yml
scripts/check-optics-pin.sh

# Regenerate Cargo.lock against the new tag:
cargo update -p optics-gfx -p optics-text -p optics-app

# Confirm remote Git resolution (no local ../optics paths):
cargo tree -i optics-gfx
cargo tree -i optics-ui-sys

# Full locked static verification (omit OPTICS_* if matching Optics is installed system-wide):
OPTICS_SOURCE_DIR=../optics OPTICS_BUILD_DIR=../optics/build cargo check --locked --workspace
OPTICS_SOURCE_DIR=../optics OPTICS_BUILD_DIR=../optics/build cargo test --locked --workspace
tools/check-docs.sh

# Single atomic promotion commit:
git add -A
git commit -m "feat(<scope>): <summary>

Adopt Optics vX.Y.Z."
git push origin main
```

### 3. Reset `local` onto `main`

Because `local`'s changes now live inside the squash commit on `main`, reset
rather than rebase (`typio-local/.cargo/config.toml` stays untouched):

```bash
cd ../typio-local
git reset --hard main
cargo check -p typio-daemon   # regenerates the local patched Cargo.lock
```

If `local` is tracked on a remote, update it with `git push --force-with-lease origin local`.

## Check the release source

The Rust dependencies and native build use the same signed release from
`https://github.com/formastack/optics`. In a canonical checkout, run
`scripts/check-optics-pin.sh` after changing the release. It compares the
published tag, the CI revision and the resolved Cargo sources. Use
`cargo metadata --locked --format-version 1` to validate the full graph.

If a local override still names the old repository, update its patch
table header to match `.cargo/optics-local.toml`. Keep other local
settings and regenerate the patched lockfile only in that worktree.

## Git Hook Guard and Maintenance

`.githooks/pre-commit` switches behavior based on whether `.cargo/config.toml`
contains `[patch."https://github.com/formastack/optics"]`:

- **Always**: refuses a staged `.cargo/config.toml`.
- **Local Optics mode (`typio-local/`)**: refuses staged `Cargo.lock` changes
  and release-shaped version bumps in `Cargo.toml` without mutating the Git
  index.
- **Canonical mode (`typio/`)**: validates `cargo metadata --locked` whenever
  `Cargo.toml` or `Cargo.lock` is staged.

### Recovering Canonical State

If a worktree's `Cargo.lock` is accidentally polluted by local paths:

```bash
rm -f .cargo/config.toml
git restore Cargo.lock
cargo check --locked --workspace
```

## See Also

- [Developer Setup](setup.md) — prerequisites, build commands, and engine loading.
- [How to Package for Distribution](../how-to/package-for-distribution.md) — staging, install manifest, and runtime dependencies.
