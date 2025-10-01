# Audai Plugin

Audio analysis plugin with real-time frequency visualization capabilities.

## Overview

The Audai plugin provides real-time audio analysis with frequency domain visualization. It uses Short-Time Fourier Transform (STF) analysis to display frequency content with a React-based web view interface for advanced graphing.

## Architecture

The codebase is organized by thread boundaries to clearly separate real-time, UI, and background processing:

```
audai/
├── src/
│   ├── lib.rs              # Main plugin implementation (AudaiPlugin)
│   ├── rt_thread/          # Real-time audio thread (latency-critical)
│   │   └── mod.rs          # Audio processing, DSP operations
│   ├── ui_thread/          # UI thread (GUI rendering)
│   │   └── mod.rs          # Web view editor, parameter controls
│   └── bg_thread/          # Background thread (non-realtime work)
│       ├── mod.rs          # Background task coordination
│       ├── filter_zone.rs  # Genetic algorithm for filter evolution
│       └── chain.rs        # Filter chain management
└── Cargo.toml
```

## Key Components

### Thread Organization

#### Real-Time Thread (`rt_thread/`)
- **Critical Path**: All audio processing happens here with strict latency requirements
- **Audio Processing**: DSP operations, buffer management
- **Lock-Free Communication**: Sends data to other threads without blocking

#### UI Thread (`ui_thread/`)
- **Web View Editor**: React-based interface for visualization
- **Parameter Controls**: Bypass button and other UI controls
- **Event Loop**: Runs at ~60Hz, receives STF data and updates display
- **Communication**: Receives data via async channels, sends parameter changes back

#### Background Thread (`bg_thread/`)
- **Filter Evolution**: Genetic algorithm for filter chain optimization
- **FilterZone**: Manages filter populations and scoring
- **Chain Management**: Creates and evaluates filter combinations
- **Non-Blocking**: Heavy computation without affecting audio performance

### Plugin Structure
- **AudaiPlugin**: Main plugin struct implementing NIH-plug traits
- **AudaiParams**: Parameter definitions including bypass control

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

### Thread Communication
- **RT → UI**: Tokio unbounded channels for STF data and diff values
- **UI → RT**: Parameter setter for bypass and other controls
- **RT → BG**: Channels for filter scoring and chain updates
- **BG → UI**: Channels for filter transfer functions

### Audio Processing (RT Thread)
- Uses `realfft` for efficient FFT operations
- Circular buffering for continuous audio analysis
- Lock-free or try-lock patterns only (never blocks)

### UI Implementation (UI Thread)
- React-based web view for visualizations
- Runs at GUI refresh rate (~60Hz)
- Polls async channels via `try_recv()` to avoid blocking

### Dependencies
- `nih_plug`: Core plugin framework
- `nih_plug_webview`: Web view components for UI
- `rust_dsp`: Shared DSP utilities
- `tokio`: Async channels for thread communication
- `baseview`: Window management

## Graph Rendering

The plugin uses a React-based web view for frequency visualization. The web view receives STF data via JSON messages and renders interactive graphs with real-time updates at the GUI refresh rate.

## Configuration

Plugin parameters and display settings are configured through the `AudaiParams` struct and can be automated by the host DAW.