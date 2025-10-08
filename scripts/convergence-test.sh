#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

cargo run -p convergence_test --release -- --sim-time 60 --fixed-filters --fixed-seed