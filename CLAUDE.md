# Audio Plugin Development Workspace

A Rust workspace for developing professional audio plugins using the NIH-plug framework. This project contains an advanced audio analysis VST3 plugin, a shared DSP library, and a custom build system for plugin bundling and distribution.

## Project Overview

This workspace develops audio plugins for digital audio workstations (DAWs) with a focus on real-time audio processing, FFT-based frequency visualization, genetic algorithms, and cross-platform compatibility. The codebase uses Rust 2024 edition with a specific nightly toolchain and follows strict linting standards.

## Workspace Structure

```
pluginTest/
├── audai/                  # Audio analysis plugin with FFT visualization
│   ├── src/
│   │   ├── lib.rs          # Main plugin implementation
│   │   ├── rt_thread/      # Real-time audio processing
│   │   ├── ui_thread/      # GUI and web view interface
│   │   ├── bg_thread/      # Background processing (genetic algorithms)
│   │   └── gui.html        # Web view HTML template
│   ├── ui/                 # Additional UI resources
│   └── Cargo.toml
│
├── rust_dsp/               # Shared DSP library
│   ├── src/
│   │   ├── lib.rs          # FFT, windowing, sine generation
│   │   └── filter/         # Digital filter implementations
│   └── Cargo.toml
│
├── xtask/                  # Custom build system
│   ├── src/
│   │   ├── lib.rs          # Bundler logic for VST3 creation
│   │   └── main.rs         # CLI entry point
│   └── Cargo.toml
│
├── scripts/                # Setup and utility scripts
│   ├── install-deps.sh     # System dependencies (Linux)
│   ├── install-cargo-deps.sh # Rust tooling installation
│   ├── build-windows.sh    # Cross-compilation helper
│   └── build-local.sh      # Local build script
│
├── .cargo/
│   └── config.toml         # Cargo aliases and environment
├── bundler.toml            # Plugin bundling configuration
├── rust-toolchain.toml     # Nightly toolchain specification
└── target/bundled/         # Output directory for VST3 bundles
```

## Tech Stack

### Core Technologies
- **Language**: Rust 2024 edition
- **Toolchain**: Nightly (nightly-2025-08-21)
- **Plugin Framework**: NIH-plug (from GitHub)
- **Build System**: Custom xtask bundler

### Audio & DSP
- **realfft**: High-performance real-valued FFT (v3.4.0)
- **circular-buffer**: Lock-free ring buffers (v1.1.0)
- **num**: Numerical types and operations (v0.4.3)
- **rand**: Random number generation (v0.9.1)
- **rand_distr**: Statistical distributions (v0.5.1)

### GUI & Visualization
- **nih_plug_webview**: Web-based plugin UIs with React integration (from GitHub)

### Build & Tooling
- **cargo_metadata**: Workspace introspection (v0.18.1)
- **goblin**: Binary parsing for macOS bundles (v0.6.1)
- **reflink**: Fast file copying for bundling
- **anyhow**: Error handling
- **serde/serde_json**: Serialization

### Cross-Platform
- **cargo-xwin**: Windows cross-compilation from Linux/macOS
- **Target platforms**: Linux, macOS (Intel/Apple Silicon), Windows

## Common Commands

### Development Workflow

```bash
# Check compilation errors
cargo check --workspace

# Build all plugins (debug)
cargo build --workspace

# Build optimized plugins
cargo build --workspace --release

# Bundle plugin for distribution (creates VST3 file)
cargo xtask bundle audai --release

# Code quality and formatting
cargo lint                  # Run Clippy lints
cargo format                # Format code with rustfmt
cargo lint_fix              # Auto-fix Clippy warnings

# Testing
cargo test --workspace      # Run all tests
cargo test -p rust_dsp      # Test DSP library only

# Setup (first time)
./scripts/install-deps.sh         # Linux system dependencies
./scripts/install-cargo-deps.sh   # Install cargo-bundler
```

### Cross-Compilation

```bash
# Build for Windows from Linux/macOS (requires cargo-xwin)
cargo build_windows --workspace

# Target platforms are configured in rust-toolchain.toml:
# - x86_64-pc-windows-msvc (Windows)
# - x86_64-apple-darwin (macOS Intel)
# - aarch64-apple-darwin (macOS Apple Silicon)
# - x86_64-unknown-linux-gnu (Linux)
```

### Plugin Installation

After bundling, install VST3 files to standard locations:

**Linux**: `~/.vst3/`
**macOS**: `~/Library/Audio/Plug-Ins/VST3/`
**Windows**: `C:\Program Files\Common Files\VST3\`

## Plugin Details

### Audai - Audio Analysis Plugin

Advanced audio analysis plugin with real-time frequency domain visualization, genetic algorithm-based filter optimization, and web-based UI.

**Key Features:**
- Real-time FFT analysis with interactive visualization
- Web-based graphing interface using React
- Genetic algorithm for filter chain optimization
- Multi-threaded architecture for performance

**Architecture:**
- **RT Thread** (`rt_thread/`): Lock-free audio processing, FFT analysis, no blocking operations
- **UI Thread** (`ui_thread/`): Web view rendering, parameter controls, runs at ~60Hz
- **BG Thread** (`bg_thread/`): Genetic algorithm for filter evolution, heavy computation off audio thread

**Parameters:**
- Bypass: Boolean parameter linked to host bypass

**Dependencies:**
- nih_plug, nih_plug_webview, rust_dsp, realfft, circular-buffer, parking_lot, serde, uuid, indexmap, rand

**Threading Communication:**
- RT → UI: Async channels for FFT data
- UI → RT: Parameter setters (lock-free)
- BG → RT: Filter chain updates
- Uses `parking_lot` mutexes and lock-free patterns

### rust_dsp - Shared DSP Library

Common digital signal processing utilities shared across plugins.

**Modules:**
- **lib.rs**: FFT operations, sine wave generation, windowing functions
- **filter/**: Digital filter design and implementation
  - `Filter` struct: IIR/FIR filter processing
  - `FilterTaps` struct: Filter coefficient management
  - `filter_design`: Coefficient calculation utilities
  - `tests`: Filter validation tests

**Key Functions:**
- `fft_audio()`: Perform FFT on audio buffers
- `generate_sine_wave()`: High-quality sine generation
- `generate_sine_wave_samples()`: Sample-based sine generation
- `apply_window()`: Windowing functions for spectral analysis
- `FreqValue` struct: Frequency domain data representation

**Dependencies:**
- realfft, num, rand, rand_distr, uuid

**Note:** Contains `main.rs` (may be for examples/testing)

## Development Guidelines

### Code Quality
The workspace enforces strict linting through workspace-level Cargo.toml:
- All Clippy warnings enabled at `pedantic` level
- Custom allow-list for audio-specific patterns (casts, float operations)
- Rust warnings: keyword_idents, trivial_casts, unsafe operations, unused items

### Build System (xtask)
Custom bundler implementation that:
- Reads `bundler.toml` for plugin metadata
- Compiles plugins to cdylib format
- Creates proper VST3 bundle structure
- Handles macOS code signing (optional)
- Supports cross-platform bundle creation
- Uses reflink for efficient file copying

### Plugin Patterns
All plugins follow NIH-plug framework patterns:
- Implement `Plugin`, `ClapPlugin`, and `Vst3Plugin` traits
- Use `#[derive(Params)]` for parameter structs
- Store parameters in `Arc<Params>` for thread-safe access
- Implement `Default` trait for initialization
- Use cdylib crate type for dynamic library output

### Thread Safety
Critical for audio plugins:
- Audio processing runs on real-time thread (strict latency requirements)
- UI updates run on separate thread (~60Hz)
- Background processing for heavy operations
- Use lock-free or try-lock patterns in RT thread
- Never block or allocate in audio callback (when possible)

### Testing
- Unit tests in rust_dsp for DSP correctness
- Integration tests recommended for filter chains
- Manual testing required for audio quality and DAW compatibility

## Toolchain & Configuration

### Rust Toolchain
**Version**: nightly-2025-08-21
**Components**: rustfmt, clippy, rust-analyzer
**Profile**: default

Locked to specific nightly for reproducible builds and Rust 2024 edition features.

### Cargo Aliases (.cargo/config.toml)
- `cargo lint` → Clippy with all targets
- `cargo lint_fix` → Auto-fix Clippy issues
- `cargo format` → Format with nightly rustfmt
- `cargo xtask` → Run bundler
- `cargo build_windows` → Cross-compile with xwin

### Environment Variables
- `XWIN_CACHE_DIR=target/xwin-cache` → Cache Windows SDK files

## Build Artifacts

**Development builds**: `target/debug/`
**Release builds**: `target/release/`
**Bundled plugins**: `target/bundled/*.vst3`

VST3 bundles are self-contained and ready for distribution or DAW loading.

## Troubleshooting

### Build Issues
- Ensure nightly toolchain is installed: `rustup toolchain install nightly-2025-08-21`
- Check system dependencies (Linux): `./scripts/install-deps.sh`
- Verify cargo tools: `./scripts/install-cargo-deps.sh`

### Cross-Compilation
- Windows: Install cargo-xwin: `cargo install cargo-xwin`
- macOS: Requires Xcode Command Line Tools

### Plugin Loading
- Verify VST3 is in correct DAW search path
- Check plugin bundle structure is correct
- macOS: May need to allow unsigned plugins in DAW settings

## License

MIT License (see individual Cargo.toml files)

## Additional Resources

- **NIH-plug docs**: https://github.com/robbert-vdh/nih-plug
- **VST3 SDK**: https://steinbergmedia.github.io/vst3_dev_portal/
- **Per-plugin docs**: See `CLAUDE.md` in `audai/` and `rust_dsp/` directories
- The UI code for audai is in the ui subfolder, you should never attempt to read gui.html
- run the scripts/run-lints.sh script in the lints folder when a task is complete to check for any issues