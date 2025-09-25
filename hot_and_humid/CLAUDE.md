# Hot and Humid Plugin

Audio reverb plugin with a focus on warm, atmospheric reverb effects.

## Overview

The Hot and Humid plugin (internally "HotHumidReverb") provides reverb processing for audio signals. It features a simpler interface compared to the Audai plugin while maintaining high-quality audio processing capabilities.

## Architecture

```
hot_and_humid/
├── src/
│   ├── lib.rs              # Main plugin implementation (HotAndHumid)
│   └── audio_processor.rs  # DSP reverb processing
└── Cargo.toml
```

## Key Components

### Plugin Structure
- **HotAndHumid**: Main plugin struct implementing NIH-plug traits
- **HotAndHumidParams**: Parameter definitions for reverb controls
- **AudioProcessor**: Real-time reverb processing engine

## Features

- High-quality reverb processing
- Parameter automation support
- Cross-platform VST3 compatibility
- Optimized for real-time audio processing

## Development Commands

```bash
# Build the plugin
cargo build -p hot_and_humid

# Bundle for distribution
cargo xtask bundle hot_and_humid --release

# Run tests
cargo test -p hot_and_humid
```

## Technical Details

### Audio Processing
- Custom reverb algorithm implementation
- Uses shared DSP utilities from `rust_dsp` crate
- Optimized for low-latency audio processing

### Dependencies
- `nih_plug`: Core plugin framework
- `nih_plug_egui`: GUI integration
- `rust_dsp`: Shared DSP utilities

## Parameters

The plugin exposes standard reverb parameters through the `HotAndHumidParams` struct, allowing for DAW automation and user control of the reverb characteristics.

## Performance

The plugin is designed for efficient real-time processing with minimal CPU overhead while maintaining high audio quality.