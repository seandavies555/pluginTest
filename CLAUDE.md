# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## Project Overview

This is a Rust-based audio plugin project that creates both VST3 and CLAP format plugins. The project consists of two main components:

- **audai** - The main audio plugin with GUI interface
- **rust_dsp** - DSP (Digital Signal Processing) library for audio processing utilities

## Key Technologies

- **NIH-plug** - Audio plugin framework for VST3/CLAP plugin development
- **egui** - Immediate mode GUI framework for plugin interface
- **realfft** - Real-valued FFT implementation for frequency domain analysis
- **circular-buffer** - Audio buffering for real-time processing
- **egui_plot** - Plotting widgets for frequency visualization

## Architecture

The project uses a Rust workspace with three main crates:

1. **audai** (`audai/`) - Main plugin crate that exports VST3/CLAP plugins
   - Contains the `Audai` struct implementing the `Plugin` trait
   - Audio processing handled by `AudioProcessor` in `audio_processor/` module
   - GUI built with egui showing frequency plots and controls

2. **rust_dsp** (`rust_dsp/`) - DSP utilities library
   - Filter design and implementation (`filter/`)
   - FFT analysis functions (`fft_audio()`)
   - Signal generation utilities (`generate_sine_wave()`)

3. **xtask** (`xtask/`) - Build automation tasks

## Common Commands

```bash
# Build the entire workspace
cargo build

# Build in release mode
cargo build --release

# Run tests
cargo test

# Run clippy linting
cargo clippy

# Format code
cargo fmt

# Build specific crate
cargo build -p audai
cargo build -p rust_dsp

# Run xtask commands
cargo xtask
```

## Plugin Development

The main plugin struct is `Audai` in `audai/src/lib.rs`. It implements:
- `Plugin` trait for core audio processing
- `ClapPlugin` trait for CLAP format support  
- `Vst3Plugin` trait for VST3 format support

Audio processing flows through the `AudioProcessor` which handles:
- Buffer management with circular buffers
- Filter chains for audio effects
- Real-time FFT analysis for frequency visualization

## GUI Architecture

The plugin uses egui for its interface, with:
- Resizable window with minimum size constraints
- Real-time frequency plot visualization using `egui_plot`
- Button controls that send commands via `mpsc::channel`
- Thread-safe communication between audio and GUI threads using `Arc<AtomicF32>`

## Build Configuration

The project uses strict linting with workspace-level Clippy and Rust lint configurations. The `deny.toml` file likely contains additional dependency auditing rules.