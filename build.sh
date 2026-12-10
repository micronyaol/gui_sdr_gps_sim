#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"

profile="${1:-release}"
if [[ $# -gt 1 || ( "$profile" != "dev" && "$profile" != "release" ) ]]; then
    echo "Usage: bash build.sh [dev|release]" >&2
    exit 1
fi

commit_count="$(git rev-list --count HEAD)"
if [[ ! "$commit_count" =~ ^[0-9]+$ ]]; then
    echo "Unable to count commits. Build from a complete Git checkout." >&2
    exit 1
fi

manifest="Cargo.toml"
current_version=$(awk '
    /^\[package\][[:space:]]*$/ { in_package = 1; next }
    /^\[/ { in_package = 0 }
    in_package && /^version[[:space:]]*=/ {
        sub(/^[^"]*"/, "")
        sub(/".*/, "")
        print
        exit
    }
' "$manifest")

if [[ ! "$current_version" =~ ^[0-9]+\.[0-9]+\.[0-9]+(\+([0-9]+))?$ ]]; then
    echo "Cargo.toml must contain a three-part version with an optional numeric +build suffix." >&2
    exit 1
fi

build_number="${BASH_REMATCH[2]:-0}"
build_number=$((build_number + 1))

# Starting at 0.2.1, each commit advances the decimal version counter.
version_counter=$((21 + commit_count))
major=$((version_counter / 100))
minor=$(((version_counter / 10) % 10))
patch=$((version_counter % 10))
version="${major}.${minor}.${patch}+${build_number}"

temporary_manifest="$(mktemp "${manifest}.XXXXXX")"
trap 'rm -f "$temporary_manifest"' EXIT
awk -v version="$version" '
    /^\[package\][[:space:]]*$/ { in_package = 1; print; next }
    /^\[/ { in_package = 0 }
    in_package && /^version[[:space:]]*=/ {
        print "version = \"" version "\""
        updated = 1
        next
    }
    { print }
    END { if (!updated) exit 1 }
' "$manifest" > "$temporary_manifest"
mv "$temporary_manifest" "$manifest"
trap - EXIT

if [[ "$profile" == "release" ]]; then
    cargo build --release
else
    cargo build
fi
