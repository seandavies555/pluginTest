# Architecture and Code Structure

## Workspace Layout
```
pluginTest/
├── audai/                  # Audio analysis plugin with web UI
│   ├── src/
│   │   ├── lib.rs         # Main plugin (Audai struct, AudaiParams)
│   │   ├── rt_thread/     # Real-time audio processing
│   │   ├── ui_thread/     # Web view UI and rendering
│   │   ├── bg_thread/     # Background processing (genetic algorithms)
│   │   │   ├── chain.rs   # Filter chain management
│   │   │   └── filter_zone.rs # Genetic algorithm
│   │   └── gui.html       # Web view HTML template
│   └── Cargo.toml
├── hot_and_humid/          # Reverb plugin
│   ├── src/
│   │   ├── lib.rs         # Main plugin (HotAndHumid struct)
│   │   └── audio_processor/ # Reverb DSP implementation
│   └── Cargo.toml
├── rust_dsp/               # Shared DSP library
│   ├── src/
│   │   ├── lib.rs         # FFT, sine generation, windowing
│   │   ├── main.rs        # Examples/testing
│   │   └── filter/        # Digital filter implementations
│   │       ├── mod.rs     # Filter, FilterTaps structs
│   │       ├── filter_design.rs # Coefficient calculation
│   │       └── tests.rs   # Filter validation
│   └── Cargo.toml
├── xtask/                  # Build automation
│   ├── src/
│   │   ├── lib.rs         # VST3 bundler implementation
│   │   └── main.rs        # CLI entry point
│   └── Cargo.toml
├── scripts/                # Setup and build scripts
└── target/bundled/         # VST3 plugin output
```

## Audai Plugin Architecture

### Multi-threaded Design
1. **RT Thread** (`rt_thread/`)
   - Lock-free audio processing
   - FFT analysis using realfft
   - Sends data to UI via async channels
   - Never blocks or allocates (when possible)

2. **UI Thread** (`ui_thread/`)
   - Web view rendering using nih_plug_webview
   - React-based visualization interface
   - Runs at ~60Hz
   - Receives FFT data via `try_recv()` polling

3. **Background Thread** (`bg_thread/`)
   - Genetic algorithm for filter optimization
   - FilterZone: manages filter populations
   - Chain: filter combination evaluation
   - Heavy computation without affecting audio

### Threading Communication
- RT → UI: Tokio unbounded channels for FFT data
- UI → RT: Parameter setters (lock-free)
- BG ↔ RT: Filter chain updates
- Uses parking_lot mutexes sparingly

### Plugin Structure
- **Audai** struct: params, audio_processor, diff, ui_rx
- **AudaiParams**: bypass parameter (linked to host)
- **RTProcessor**: real-time audio processing state

## Hot and Humid Plugin Architecture

### Simple Single-threaded Design
- **HotAndHumid** struct: params, audio_processor
- **HotAndHumidParams**: minimal parameters (_editor_state placeholder)
- **AudioProcessor** module: reverb DSP implementation
- No complex threading or UI framework

## Shared DSP Library (rust_dsp)

### Core Components
- **FFT Operations**: `fft_audio()` for frequency analysis
- **Sine Generation**: `generate_sine_wave()`, `generate_sine_wave_samples()`
- **Windowing**: `apply_window()` for spectral analysis
- **FreqValue** struct: frequency domain representation
- **Filter Module**: Filter, FilterTaps for IIR/FIR processing

### Used by Plugins
- audai: FFT analysis, windowing, filters
- hot_and_humid: potentially filters (minimal deps in Cargo.toml)

## Build System (xtask)

Custom bundler that:
- Reads `bundler.toml` for plugin metadata
- Compiles plugins to cdylib format
- Creates VST3 bundle structure
- Handles macOS code signing
- Uses reflink for efficient copying
- Supports cross-platform builds

## NIH-plug Framework Patterns

All plugins implement:
- `Plugin` trait: core functionality
- `ClapPlugin` trait: CLAP format support
- `Vst3Plugin` trait: VST3 format support
- `#[derive(Params)]` for parameter structs
- `Arc<Params>` for thread-safe parameter access
- `Default` trait for initialization
- cdylib crate type for dynamic library output