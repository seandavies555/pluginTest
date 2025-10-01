# Project Overview

## Purpose
This is a Rust workspace for developing audio plugins using the NIH-plug framework. The project contains two VST3 audio plugins, a shared DSP library, and a custom build system.

## Main Components
1. **audai** - Audio analysis plugin with FFT visualization and web-based UI (React)
2. **hot_and_humid** - Audio reverb plugin with minimal UI
3. **rust_dsp** - Shared digital signal processing library
4. **xtask** - Build automation binary for VST3 plugin bundling

## Tech Stack
- **Language**: Rust 2024 edition
- **Toolchain**: Nightly (nightly-2025-08-21)
- **Plugin Framework**: NIH-plug (from GitHub)
- **GUI**: nih_plug_webview for web-based interfaces (audai only)
- **DSP Libraries**: realfft, circular-buffer, num, rand
- **Build System**: Custom xtask bundler

## Target Platforms
- VST3 plugin format
- Cross-platform: Linux, macOS (Intel/Apple Silicon), Windows
- Cross-compilation support via cargo-xwin
- Development on Linux (WSL2 supported)

## Key Dependencies
- nih_plug: Core audio plugin framework (git dependency)
- nih_plug_webview: Web view integration for audai UI
- realfft: Efficient real-valued FFT (v3.4.0)
- parking_lot: High-performance synchronization (v0.12.4)
- circular-buffer: Ring buffer for audio (v1.1.0)
- num: Numerical operations (v0.4.3)
- rand/rand_distr: Random generation (v0.9.1/v0.5.1)

## Build Artifacts
- Bundled VST3 plugins in `target/bundled/`
- Configured via `bundler.toml`
- Self-contained and ready for DAW loading