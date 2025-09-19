#!/bin/bash

sudo apt update
sudo apt install libglew-dev libx11-xcb-dev libxcursor-dev libasound2-dev gcc-mingw-w64 libjack-dev libxcb-icccm4-dev libxcb-dri2-0-dev -y

cargo install cargo-deny --locked
cargo install cargo-audit --locked
cargo install cargo-xwin --locked
