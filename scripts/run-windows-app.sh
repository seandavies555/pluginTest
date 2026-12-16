#!/bin/bash

# Build and launch the Windows standalone Audai app (from WSL or Git Bash).
# Usage:
#   ./scripts/run-windows-app.sh           # Build release and launch in Windows
#   ./scripts/run-windows-app.sh --debug   # Build debug (faster rebuild) and launch in Windows

set -euf -o pipefail

here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)
repo_root=$(cd "$here/.." && pwd)

profile_flag="--release"
profile_dir="release"
app_args=()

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
        --)
            shift
            app_args+=("$@")
            break
            ;;
        *)
            app_args+=("$1")
            shift
            ;;
    esac
done

cd "$repo_root"

# shellcheck source=scripts/setup-asio-env.sh
source "$here/setup-asio-env.sh"
setup_windows_asio_env "$repo_root"

host_os=$(uname -s)
case "$host_os" in
    MINGW*|MSYS*|CYGWIN*)
        cargo build -p audai-app --target x86_64-pc-windows-msvc $profile_flag
        ;;
    *)
        cargo xwin build -p audai-app --target x86_64-pc-windows-msvc $profile_flag
        ;;
esac

mkdir -p target/bundled
exe="target/bundled/audai-app-windows-x86_64.exe"
cp -f "target/x86_64-pc-windows-msvc/$profile_dir/audai-app.exe" "$exe"
chmod +x "$exe"

echo "==> Launching $exe in Windows..."
exec "$exe" ${app_args[@]+"${app_args[@]}"}
