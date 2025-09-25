# Audai Plugin

Audio analysis plugin with real-time frequency visualization capabilities.

## Overview

The Audai plugin provides real-time audio analysis with frequency domain visualization. It uses Short-Time Fourier Transform (STF) analysis to display frequency content and includes both native egui components and web view integration for advanced graphing.

## Architecture

```
audai/
├── src/
│   ├── lib.rs              # Main plugin implementation (AudaiPlugin)
│   ├── editor.rs           # GUI implementation with egui and web view
│   └── audio_processor/    # DSP processing modules
│       ├── mod.rs          # Main audio processor
│       └── filter_zone.rs  # Filter analysis and scoring
└── Cargo.toml
```

## Key Components

### Plugin Structure
- **AudaiPlugin**: Main plugin struct implementing NIH-plug traits
- **AudaiParams**: Parameter definitions for the plugin
- **AudioProcessor**: Real-time audio processing and analysis
- **FilterZone**: Frequency domain analysis and filtering

### UI Components
- **egui Integration**: Native plugin interface
- **Web View**: Advanced graph rendering for frequency visualization
- **STF Visualization**: Real-time frequency domain plotting

## Features

- Real-time frequency analysis using FFT
- Interactive frequency visualization
- Web-based graphing with advanced plotting capabilities
- Parameter automation support
- Cross-platform VST3 compatibility

## Development Commands

```bash
# Build the plugin
cargo build -p audai

# Bundle for distribution
cargo xtask bundle audai --release

# Run tests
cargo test -p audai
```

## Technical Details

### Audio Processing
- Uses `realfft` for efficient FFT operations
- Circular buffering for continuous audio analysis
- Thread-safe communication between audio and UI threads

### UI Implementation
- egui for native plugin controls
- Web view integration for complex visualizations
- Real-time data streaming from audio thread to UI

### Dependencies
- `nih_plug`: Core plugin framework
- `nih_plug_egui`: GUI integration
- `nih_plug_webview`: Web view components
- `rust_dsp`: Shared DSP utilities

## Graph Rendering

The plugin includes both egui-based plots and web view graphs for frequency visualization. The web view component handles more complex graphing scenarios and provides better performance for real-time data visualization.

## Configuration

Plugin parameters and display settings are configured through the `AudaiParams` struct and can be automated by the host DAW.