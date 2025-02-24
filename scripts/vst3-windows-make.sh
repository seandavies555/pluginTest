#!/bin/bash

# See: https://sipb.mit.edu/doc/safe-shell/
set -euf -o pipefail

# Get the directory of this script in a relatively robust fashion (pun intended). See:
# http://www.binaryphile.com/bash/2020/01/12/determining-the-location-of-your-script-in-bash.html
here=$(cd "$(dirname "$BASH_SOURCE")"; cd -P "$(dirname "$(readlink "$BASH_SOURCE" || echo .)")"; pwd)

cargo build --target x86_64-pc-windows-gnu -p audai -p gain_gui_egui
cp -f "${here}/../target/x86_64-pc-windows-gnu/debug/audai.dll" "/mnt/c/Program Files/Common Files/VST3/SeansTests/audai.vst3"
cp -f "${here}/../target/x86_64-pc-windows-gnu/debug/gain_gui_egui.dll" "/mnt/c/Program Files/Common Files/VST3/SeansTests/gain_gui_egui_default.vst3"