#!/bin/bash

# Helper sourced by build-all.sh and run-windows-app.sh to prepare Steinberg ASIO SDK
# and LLVM archiver environment variables for Linux -> Windows (`cargo-xwin`) builds.

setup_windows_asio_env() {
    local repo_root="$1"
    local host_os
    host_os=$(uname -s)

    local asio_dir="${CPAL_ASIO_DIR:-$repo_root/.asio-sdk}"
    if [[ ! -d "$asio_dir/host" ]]; then
        echo "==> Downloading Steinberg ASIO SDK into $asio_dir..."
        local tmp_dir="$repo_root/.asio-sdk-tmp"
        rm -rf "$tmp_dir"
        mkdir -p "$tmp_dir"
        curl -L --fail --output "$tmp_dir/asio_sdk.zip" https://www.steinberg.net/asiosdk
        unzip -q -o "$tmp_dir/asio_sdk.zip" -d "$tmp_dir"
        rm -rf "$asio_dir"
        local extracted
        extracted=$(find "$tmp_dir" -mindepth 1 -maxdepth 1 -type d | head -n 1)
        mv "$extracted" "$asio_dir"
        rm -rf "$tmp_dir"
    fi

    export CPAL_ASIO_DIR="$asio_dir"
    export CPLUS_INCLUDE_PATH="$asio_dir${CPLUS_INCLUDE_PATH:+:$CPLUS_INCLUDE_PATH}"

    if [[ "$host_os" != MINGW* && "$host_os" != MSYS* && "$host_os" != CYGWIN* ]]; then
        export VCINSTALLDIR=1
        if ! command -v llvm-lib >/dev/null 2>&1; then
            local versioned_lib=""
            for cand in llvm-lib-19 llvm-lib-18 llvm-lib-17 llvm-lib-16 llvm-lib-15 llvm-lib-14; do
                if command -v "$cand" >/dev/null 2>&1; then
                    versioned_lib=$(command -v "$cand")
                    break
                fi
            done
            if [[ -n "$versioned_lib" ]]; then
                mkdir -p "$asio_dir/.bin"
                ln -sf "$versioned_lib" "$asio_dir/.bin/llvm-lib"
                export PATH="$asio_dir/.bin:$PATH"
            fi
        fi
    fi
}
