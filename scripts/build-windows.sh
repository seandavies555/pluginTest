#!/bin/bash

set -euf -o pipefail

here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)
cargo xtask bundle audai --target x86_64-pc-windows-msvc "$@"
