#!/usr/bin/env bash
set -euo pipefail

cd "$(dirname "${BASH_SOURCE[0]}")"

profile="${1:-release}"
target="${2:-}"
if [[ $# -gt 2 || ( "$profile" != "dev" && "$profile" != "release" ) || ( -n "$target" && ! "$target" =~ ^[A-Za-z0-9_-]+$ ) ]]; then
    echo "Usage: bash build.sh [dev|release] [rust-target]" >&2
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

if [[ -n "$target" ]]; then
    cargo_target=(--target "$target")
    output_root="target/$target"
else
    cargo_target=()
    output_root="target"
fi

if [[ "$profile" == "release" ]]; then
    cargo build --release "${cargo_target[@]}"
    output_dir="$output_root/release"
else
    cargo build "${cargo_target[@]}"
    output_dir="$output_root/debug"
fi

# Keep the full offline map cached in ./map, but ship only its global
# overview (zoom 0-4) next to the executable.
if [[ ! -f map/complete.stamp ]]; then
    echo "Downloading the offline base map (first build only)..."
    "$output_dir/gui_sdr_gps_sim" --download-map \
        || echo "Warning: offline base map download failed; this build ships without it." >&2
fi
if [[ -f map/complete.stamp ]]; then
    map_stage="$output_dir/map-overview-stage"
    map_output="$output_dir/map"
    rm -rf "$map_stage"
    mkdir -p "$map_stage"
    for zoom in 0 1 2 3 4; do
        if [[ -d "map/$zoom" ]]; then
            cp -a "map/$zoom" "$map_stage/$zoom"
        fi
    done
    cp -p map/complete.stamp "$map_stage/complete.stamp"
    rm -rf "$map_output"
    mv "$map_stage" "$map_output"
else
    rm -rf "$output_dir/map"
fi
