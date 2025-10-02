#!/bin/bash

sudo apt-get update

packagelist=(
    libglib2.0-dev 
    libgtk-3-dev 
    libsoup-3.0-dev 
    libwebkit2gtk-4.1-dev 
    libx11-dev 
    libx11-xcb-dev 
    libxcb-icccm4-dev 
    libxcb1-dev 
    libxcursor-dev 
)
sudo apt-get install ${packagelist[@]} -y --no-install-recommends --no-install-suggests


