# Project Overview

## Purpose
This is a Rust workspace for developing audio plugins using the NIH-plug framework. The project contains two main audio plugins that compile to VST3 format for use in digital audio workstations (DAWs).

## Main Components
1. **audai** - Audio analysis plugin with frequency visualization and egui-based UI
2. **hot_and_humid** - Audio reverb plugin ("HotHumidReverb") 
3. **rust_dsp** - Shared digital signal processing library with audio utilities
4. **nih_plug_xtask** - Local copy of NIH-plug's build tools and bundling utilities
5. **xtask** - Build automation binary for plugin bundling

## Tech Stack
- **Language**: Rust (2024 edition)
- **Plugin Framework**: NIH-plug (audio plugin framework)
- **GUI**: egui (for plugin interfaces)
- **DSP Libraries**: realfft, circular-buffer, num
- **Build System**: Cargo workspace with custom xtask bundling

## Target Platforms
- VST3 plugin format
- Cross-compilation support for Windows via cargo-xwin
- Development on Linux (WSL2 supported)

## Key Dependencies
- nih_plug: Core audio plugin framework (pinned git revision)
- nih_plug_egui: GUI integration for NIH-plug
- egui_plot: Plotting widgets for frequency visualization
- realfft: Efficient real-valued FFT operations
- parking_lot: High-performance synchronization primitives
- circular-buffer: Ring buffer for audio processing