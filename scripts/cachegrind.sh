#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

# Get the directory of this script in a relatively robust fashion (pun intended). See:
# http://www.binaryphile.com/bash/2020/01/12/determining-the-location-of-your-script-in-bash.html
here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)

cd $here/..

cargo build -p convergence_test --profile release-symbols

valgrind --tool=cachegrind --cachegrind-out-file=cachegrind.out.1 --cache-sim=yes --branch-sim=yes ./target/release-symbols/convergence_test --sim-time 10 --fixed-filters --fixed-seed





cg_annotate cachegrind.out.1 > output.txt