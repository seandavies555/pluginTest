#!/bin/bash

# Unified multi-platform VST3 build script for Audai (pure Rust, no Node/WebView).
# Usage:
#   ./scripts/build-all.sh                # Build Linux + Windows release VST3s (on Linux)
#   ./scripts/build-all.sh --debug        # Build debug profile instead of release
#   ./scripts/build-all.sh --targets linux,windows
#   ./scripts/build-all.sh --targets macos  # Universal macOS VST3 (run on macOS)

set -euf -o pipefail

here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)
repo_root=$(cd "$here/.." && pwd)

profile_flag="--release"
targets=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug)
            profile_flag=""
            shift
            ;;
        --release)
            profile_flag="--release"
            shift
            ;;
        --targets)
            targets="${2:?missing argument for --targets}"
            shift 2
            ;;
        --targets=*)
            targets="${1#*=}"
            shift
            ;;
        *)
            echo "Unknown option: $1" >&2
            exit 1
            ;;
    esac
done

host_os=$(uname -s)
if [[ -z "$targets" ]]; then
    case "$host_os" in
        Linux)
            targets="linux,windows"
            ;;
        Darwin)
            targets="macos,windows"
            ;;
        MINGW*|MSYS*|CYGWIN*)
            targets="windows"
            ;;
        *)
            echo "Unsupported host OS: $host_os" >&2
            exit 1
            ;;
    esac
fi

cd "$repo_root"

IFS=',' read -ra target_list <<< "$targets"
for target in "${target_list[@]}"; do
    case "$target" in
        linux)
            echo "==> Building Audai VST3 for Linux (x86_64-unknown-linux-gnu)..."
            cargo xtask bundle audai --target x86_64-unknown-linux-gnu $profile_flag
            ;;
        windows)
            echo "==> Building Audai VST3 for Windows (x86_64-pc-windows-msvc)..."
            cargo xtask bundle audai --target x86_64-pc-windows-msvc $profile_flag
            ;;
        macos)
            if [[ "$host_os" != "Darwin" ]]; then
                echo "ERROR: Universal macOS builds require a macOS host (use GitHub Actions workflow 'Create and Bundle')." >&2
                exit 1
            fi
            echo "==> Building Audai VST3 for macOS Universal (x86_64 + aarch64)..."
            cargo xtask bundle-universal audai $profile_flag
            ;;
        *)
            echo "Unknown target '$target' (expected: linux, windows, macos)" >&2
            exit 1
            ;;
    esac
done

echo "==> Bundled VST3 output in: $repo_root/target/bundled/Audai.vst3"
ls -la "$repo_root/target/bundled/Audai.vst3/Contents" 2>/dev/null || true
