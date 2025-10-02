#!/bin/bash

sudo apt update

packagelist=(
    libwebkit2gtk-4.1-dev 
    libsoup-3.0-dev 
    libglib2.0-dev 
    libgtk-3-dev 
    libglew-dev 
    libx11-xcb-dev 
    libxcursor-dev 
    libasound2-dev 
    libjack-dev 
    libxcb-icccm4-dev 
    libxcb-dri2-0-dev 
    libx11-dev 
    libxcb1-dev 
    libgl1-mesa-dev
)
sudo apt-get install ${packagelist[@]} -y --no-install-recommends --no-install-suggests


