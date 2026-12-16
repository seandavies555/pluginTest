#!/bin/bash

# Unified multi-platform build script for Audai VST3 + Standalone App.
# Usage:
#   ./scripts/build-all.sh                # Build Linux + Windows release VST3 & standalone app
#   ./scripts/build-all.sh --debug        # Build debug profile instead of release
#   ./scripts/build-all.sh --targets linux,windows
#   ./scripts/build-all.sh --targets macos  # Universal macOS VST3 & app (run on macOS)

set -euf -o pipefail

here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)
repo_root=$(cd "$here/.." && pwd)

profile_flag="--release"
profile_dir="release"
targets=""

while [[ $# -gt 0 ]]; do
    case "$1" in
        --debug)
            profile_flag=""
            profile_dir="debug"
            shift
            ;;
        --release)
            profile_flag="--release"
            profile_dir="release"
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
mkdir -p target/bundled

IFS=',' read -ra target_list <<< "$targets"
for target in "${target_list[@]}"; do
    case "$target" in
        linux)
            echo "==> Building Audai VST3 + Standalone for Linux (x86_64-unknown-linux-gnu)..."
            cargo xtask bundle audai-vst3 --target x86_64-unknown-linux-gnu $profile_flag
            cargo build -p audai-app --target x86_64-unknown-linux-gnu $profile_flag
            cp -f "target/x86_64-unknown-linux-gnu/$profile_dir/audai-app" target/bundled/audai-app-linux-x86_64
            ;;
        windows)
            echo "==> Building Audai VST3 + Standalone for Windows (x86_64-pc-windows-msvc)..."
            # shellcheck source=scripts/setup-asio-env.sh
            source "$here/setup-asio-env.sh"
            setup_windows_asio_env "$repo_root"
            cargo xtask bundle audai-vst3 --target x86_64-pc-windows-msvc $profile_flag
            cargo xwin build -p audai-app --target x86_64-pc-windows-msvc $profile_flag
            cp -f "target/x86_64-pc-windows-msvc/$profile_dir/audai-app.exe" target/bundled/audai-app-windows-x86_64.exe
            ;;
        macos)
            if [[ "$host_os" != "Darwin" ]]; then
                echo "ERROR: Universal macOS builds require a macOS host (use GitHub Actions workflow 'Create and Bundle')." >&2
                exit 1
            fi
            echo "==> Building Audai VST3 + Standalone for macOS Universal (x86_64 + aarch64)..."
            cargo xtask bundle-universal audai-vst3 $profile_flag
            cargo xtask bundle-universal audai-app $profile_flag
            ;;
        *)
            echo "Unknown target '$target' (expected: linux, windows, macos)" >&2
            exit 1
            ;;
    esac
done

echo "==> Bundled outputs in: $repo_root/target/bundled/"
ls -lh "$repo_root/target/bundled"
ls -la "$repo_root/target/bundled/Audai.vst3/Contents" 2>/dev/null || true
