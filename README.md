# Audai — Autonomous Room Correction (VST3 + Standalone)

Pure-Rust autonomous room correction suite built on pinned stable Rust (`1.100.1`), producing both a **VST3 plugin** and a **standalone desktop application** from one shared DSP, engine, and `egui` UI codebase.

## Features

- **Two Optimization Modes:**
  - **Fast Calibration:** Welch power-spectrum transfer-function estimation + deterministic greedy/coordinate-descent parametric EQ fitting (~5 s).
  - **Genetic Algorithm:** Continuous evolutionary search with adaptive mutation annealing and music-energy weighting.
- **Flexible EQ & Target:** Stereo Linked or Dual-Mono L/R chains, configurable target tilt (dB/oct), cut-only default with optional boost, optional LowShelf / HighShelf filters, and GCC-PHAT acoustic delay auto-detection.
- **Standalone Routing:** On-Device EQ (`Ref In + Mic -> Out`, default) and Pink Noise Calibration (`Pink Noise -> Out + Mic`) across WASAPI, ASIO, CoreAudio, ALSA, and direct AES67 (RTP L24 + SAP/SDP + PTPv2 GM).
- **Persistence & Presets:** Learned filter chains persist in DAW project state (VST3) and local app state (standalone), with JSON preset export/import.

## Building

### Linux Prerequisites
```bash
./scripts/install-deps.sh
./scripts/cargo-deps.sh
```

### Build VST3 + Standalone (Single Script)
```bash
# On Linux: builds Linux + Windows VST3 bundle & standalone executables
./scripts/build-all.sh

# Specific targets
./scripts/build-all.sh --targets linux
./scripts/build-all.sh --targets windows
./scripts/build-all.sh --targets macos   # Universal x86_64 + aarch64 (run on macOS)
```

Outputs are written to `target/bundled/`:
- `Audai.vst3` (multi-platform VST3 bundle)
- `audai-app-linux-x86_64` / `audai-app-windows-x86_64.exe` (or `audai-app.app` on macOS)

### End-to-End Verification
```bash
cargo fmt --all -- --check
cargo lint -- -Dwarnings
cargo run -p e2e-test --release
```
