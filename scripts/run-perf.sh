#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

# Get the directory of this script in a relatively robust fashion (pun intended). See:
# http://www.binaryphile.com/bash/2020/01/12/determining-the-location-of-your-script-in-bash.html
here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)

cargo build -p convergence_test --profile release-symbols

FILE="$here/../perf.data"

if [ -f "$FILE" ]; then
  rm "$FILE"
fi

perf record  $here/../target/release-symbols/convergence_test --sim-time 60 --fixed-filters --fixed-seed

sleep 2

perf report