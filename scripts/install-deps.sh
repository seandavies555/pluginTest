#!/bin/bash

set -euf -o pipefail

packages=(
    libasound2-dev
    libgl1-mesa-dev
    libx11-dev
    libx11-xcb-dev
    libxcb-icccm4-dev
    libxcb1-dev
    libxcursor-dev
)

if [[ "${1:-}" == "--print" ]]; then
    echo "${packages[*]}"
    exit 0
fi

sudo apt-get update
sudo apt-get install -y --no-install-recommends --no-install-suggests "${packages[@]}"
