#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

# Get the directory of this script in a relatively robust fashion (pun intended). See:
# http://www.binaryphile.com/bash/2020/01/12/determining-the-location-of-your-script-in-bash.html
here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)

npm install --prefix "${here}/../audai/ui"
npm run build --prefix "${here}/../audai/ui"
cargo xtask bundle audai --target x86_64-pc-windows-msvc
cp -f "${here}/../target/bundled/Audai.vst3/Contents/x86_64-win/Audai.vst3" "/mnt/c/Program Files/Common Files/VST3/SeansTests/Audai.vst3"
