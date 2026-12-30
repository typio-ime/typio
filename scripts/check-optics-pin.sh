#!/bin/sh
# Verify that the Optics pin is one consistent release:
#   1. every tagged Optics dependency in Cargo.toml names the same tag
#      (delegated to scripts/optics-release-ref.sh), and
#   2. the CI workflow's OPTICS_PINNED_REF is the commit that tag points to,
#      so CI builds the same native tree the Rust bindings were tagged from.
#
# Resolves the tag with `git ls-remote`, so it needs network access to the
# Optics repository. Run from the repository root.
set -eu

source_url=https://github.com/formastack/optics
repo_url=${OPTICS_REPO_URL:-$source_url}
workflow=${1:-.github/workflows/ci.yml}

tag=$(scripts/optics-release-ref.sh Cargo.toml)

pinned=$(sed -n 's/^  OPTICS_PINNED_REF: \([0-9a-f]\{40\}\)$/\1/p' "$workflow")
if [ -z "$pinned" ]; then
    printf 'error: no 40-hex OPTICS_PINNED_REF in %s\n' "$workflow" >&2
    exit 1
fi

refs=$(git ls-remote "$repo_url" "refs/tags/$tag" "refs/tags/$tag^{}")
if [ -z "$refs" ]; then
    printf 'error: tag %s is not published at %s\n' "$tag" "$repo_url" >&2
    exit 1
fi
# An annotated tag lists the tag object and its peeled commit (`^{}`); a
# lightweight tag lists only the commit.
commit=$(printf '%s\n' "$refs" | awk '$2 ~ /\^\{\}$/ { print $1 }')
if [ -z "$commit" ]; then
    commit=$(printf '%s\n' "$refs" | awk 'NR == 1 { print $1 }')
fi

if [ "$commit" != "$pinned" ]; then
    printf 'error: Cargo.toml pins Optics %s (commit %s), but %s sets OPTICS_PINNED_REF=%s\n' \
        "$tag" "$commit" "$workflow" "$pinned" >&2
    exit 1
fi

# Cargo can retain a previous commit even when the tag name is unchanged.
# Reject stale or mixed SDK sources before building any native libraries.
locked=$(sed -n 's|^source = "\(git+https://github\.com/[^/]*/optics?.*\)"$|\1|p' Cargo.lock | sort -u)
if [ "$locked" != "git+$source_url?tag=$tag#$commit" ]; then
    printf 'error: Cargo.lock must resolve Optics %s to %s at %s\n' "$tag" "$commit" "$source_url" >&2
    exit 1
fi

printf 'Optics pin consistent: %s = %s\n' "$tag" "$commit"
