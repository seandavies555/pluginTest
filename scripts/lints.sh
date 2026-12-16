#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

cargo lint_fix
cargo fmt
