# Audai Audio Plugin

Pure-Rust VST3 plugin for autonomous room correction using real-time biquad filtering, FFT power-spectrum analysis, genetic algorithm filter optimization, and a native `egui` GUI (`nih_plug_egui`).

## Building from Source

### Prerequisites

#### All Platforms
- Rust toolchain (pinned in [rust-toolchain.toml](rust-toolchain.toml) to stable `1.100.1`)
- Git

#### Linux
```bash
./scripts/install-deps.sh
./scripts/cargo-deps.sh
```

#### macOS
```bash
xcode-select --install
```

#### Windows
Visual Studio Build Tools with C++ development tools installed.

### Single-Command Multi-Platform Build

Build VST3 bundles using a single script (no Node/npm or WebView runtime needed):

```bash
# On Linux: builds both Linux (x86_64) and Windows (x86_64 via cargo-xwin) release VST3s
./scripts/build-all.sh

# Select specific targets
./scripts/build-all.sh --targets linux
./scripts/build-all.sh --targets windows
./scripts/build-all.sh --targets macos   # Universal x86_64 + aarch64 (run on macOS)
```

Output bundle location: `target/bundled/Audai.vst3`

For macOS Universal + Linux + Windows CI builds, trigger the **Create and Bundle** GitHub Actions workflow (`.github/workflows/bundle.yaml`).

### Installing the Plugin

- **Linux:** `~/.vst3/`
- **macOS:** `~/Library/Audio/Plug-Ins/VST3/`
- **Windows:** `C:\Program Files\Common Files\VST3\`
