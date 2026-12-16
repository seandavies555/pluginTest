# Audai — Roadmap

## Current Status

Audai is a pure-Rust autonomous room-correction tool shipping as both a **VST3 plugin** (`audai-vst3`) and a **standalone desktop application** (`audai-app`), featuring:

- Welch power-spectrum transfer-function estimation with acoustic delay compensation (manual + GCC-PHAT auto-detection)
- Dual optimization modes: **Fast Calibration** (deterministic greedy + coordinate-descent parametric EQ) and **Genetic Algorithm**
- Configurable EQ topology (Bell, LowShelf, HighShelf, cut/boost bounds, Linked Stereo or Dual-Mono L/R) and target tilt curve
- Standalone On-Device EQ and Pink Noise Calibration routing via `cpal` (WASAPI, ASIO, CoreAudio, ALSA) and direct pure-Rust AES67 (`audai-aes67`)
- Shared `egui` UI with live frequency-response traces, filter cards, fitness history sparkline, DAW/app state persistence, and JSON preset export/import
- Single-script multi-platform release bundling (`scripts/build-all.sh`), strict Clippy CI, and end-to-end verification (`e2e-test`)

## Remaining Planned Features

- **A/B chain comparison slots** — switch directly between two learned or imported filter chains
- **External target curve import** — load custom house/Harman/REW `.txt` target curves in addition to tilt slope
- **Distribution & packaging** — tagged GitHub Releases and native installers (`.msi`, `.pkg`, `.deb`)
