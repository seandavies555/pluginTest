# Architecture and Code Structure

## Workspace Layout
```
pluginTest/
├── audai/                  # Audio analysis plugin
│   ├── src/
│   │   ├── lib.rs         # Main plugin implementation  
│   │   └── audio_processor.rs # DSP processing logic
│   └── Cargo.toml
├── hot_and_humid/          # Reverb plugin
│   ├── src/
│   │   ├── lib.rs         # Main plugin implementation
│   │   └── audio_processor.rs # DSP processing logic
│   └── Cargo.toml
├── rust_dsp/               # Shared DSP library
│   ├── src/
│   │   ├── lib.rs         # Audio utilities (FFT, sine gen, windowing)
│   │   └── filter.rs      # Digital filter implementations
│   └── Cargo.toml
├── nih_plug_xtask/         # Build tools (local copy)
├── xtask/                  # Build automation binary
├── scripts/                # Shell scripts for setup
└── target/bundled/         # Output directory for VST3 plugins
```

## Plugin Architecture Pattern

### NIH-plug Structure (both plugins follow this):
1. **Plugin Struct** (`Audai`, `HotAndHumid`)
   - Contains parameters and audio processor
   - Implements `Plugin`, `ClapPlugin`, `Vst3Plugin` traits

2. **Parameters Struct** (`AudaiParams`, `HotAndHumidParams`) 
   - Uses `#[derive(Params)]` macro
   - Stores UI state and plugin parameters

3. **Audio Processor Module**
   - Separate module for DSP logic
   - Handles real-time audio processing
   - Initialized in plugin's `initialize()` method

### Key Plugin Differences:
- **Audai**: Has UI with frequency visualization, uses egui_plot
- **HotAndHumid**: Simpler reverb plugin, minimal UI

## Shared DSP Library (`rust_dsp`)
- **Core Functions**: FFT analysis, sine generation, windowing
- **Filter Module**: Digital filter implementations  
- **FreqValue Struct**: Frequency domain representation
- **Used by both plugins** for common DSP operations

## Build System Architecture
- **NIH-plug xtask**: Custom bundling system that creates VST3 files
- **Bundler Config**: `bundler.toml` defines plugin display names
- **Cross-compilation**: Support via cargo-xwin for Windows targets
- **Output**: VST3 plugins suitable for DAW loading

## Dependency Architecture
- **NIH-plug**: Core framework (pinned to specific git revision)
- **egui**: GUI framework for plugin interfaces
- **realfft**: Efficient FFT operations
- **Shared workspace deps**: All plugins use same versions for consistency

## Threading and Synchronization  
- **parking_lot**: Used for high-performance locks in audio context
- **mpsc channels**: For UI-to-audio thread communication (Audai)
- **Arc<AtomicF32>**: For lock-free data sharing between threads