# Audio Plugin Development Project

This is a Rust workspace for developing audio plugins using the NIH-plug framework. The project contains two main audio plugins that compile to VST3 format for use in digital audio workstations (DAWs).

## Project Structure

```
pluginTest/
├── audai/                  # Audio analysis plugin with frequency visualization
├── hot_and_humid/          # Audio reverb plugin ("HotHumidReverb")
├── rust_dsp/               # Shared digital signal processing library
├── nih_plug_xtask/         # Build tools (local NIH-plug copy)
├── nih_plug_webview/       # Web view integration for plugin UIs
├── xtask/                  # Build automation binary
├── scripts/                # Setup and utility scripts
└── target/bundled/         # Output directory for VST3 plugins
```

## Tech Stack

- **Language**: Rust (2024 edition)
- **Plugin Framework**: NIH-plug (audio plugin framework)
- **GUI**: egui and web view integration
- **DSP Libraries**: realfft, circular-buffer, num
- **Build System**: Cargo workspace with custom xtask bundling

## Common Commands

### Development Workflow
```bash
# Check compilation
cargo check --workspace

# Build all plugins
cargo build --workspace --release

# Bundle plugins for distribution (creates VST3 files)
cargo xtask bundle audai --release
cargo xtask bundle hot_and_humid --release

# Code quality
cargo lint
cargo format
cargo test --workspace

# Install required tools
./scripts/install-cargo-deps.sh
```

### Cross-compilation
```bash
# Build for Windows (requires cargo-xwin)
cargo build_windows --workspace
```

## Plugin Details

### Audai Plugin
- Audio analysis with real-time frequency visualization
- Uses egui for UI and web view components for graphs
- Includes STF (Short-Time Fourier) analysis
- Located in `audai/` directory

### Hot and Humid Plugin
- Audio reverb effect
- Simpler UI compared to Audai
- Located in `hot_and_humid/` directory

## Development Notes

- All plugins use NIH-plug framework patterns
- Shared DSP code is in the `rust_dsp` crate
- VST3 output files are generated in `target/bundled/`
- Use `cargo xtask bundle <plugin_name>` for final plugin distribution
- The project supports both native compilation and Windows cross-compilation

## Testing Plugins

After bundling, VST3 files can be loaded in compatible DAWs for testing. The bundled plugins are self-contained and ready for distribution.