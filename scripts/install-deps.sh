#!/bin/bash

sudo apt-get update

packagelist=(
    #libasound2-dev 
    #libgl1-mesa-dev
    #libglew-dev 
    libglib2.0-dev 
    libgtk-3-dev 
    #libjack-dev 
    libsoup-3.0-dev 
    libwebkit2gtk-4.1-dev 
    libx11-dev 
    libx11-xcb-dev 
    #libxcb-dri2-0-dev 
    libxcb-icccm4-dev 
    libxcb1-dev 
    libxcursor-dev 
)
sudo apt-get install ${packagelist[@]} -y --no-install-recommends --no-install-suggests


