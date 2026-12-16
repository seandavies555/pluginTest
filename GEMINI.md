# GEMINI.md — Audai Workspace Guide

## Coding Preferences

- **Minimal comments:** Avoid adding comments whenever the code can be made self-explanatory through clear naming and structure. Only comment genuinely non-obvious constraints (e.g., `SAFETY:` invariants, subtle DSP/acoustic tradeoffs, or why a workspace lint is permanently allowed).
- **End-to-end tests over unit tests:** Avoid adding unit tests unless strictly necessary. Prefer end-to-end tests (`e2e-test`) and full multi-platform bundle builds to verify real behavior.
- **Pure Rust, stable toolchain:** Keep the project 100% pure Rust on the pinned stable toolchain in `rust-toolchain.toml` (`1.100.1`, Rust 2024 edition). Avoid nightly-only features, Node/JS toolchains, or WebView dependencies.

## Workspace Architecture

Shared pure-Rust core powering both a **VST3 plugin** and a **standalone desktop application**:

- `crates/audai-dsp` — Pure math (zero threads/I/O): `f64` TDF-II biquads (`Bell`, `LowShelf`, `HighShelf`, `LowPass`, `HighPass`), `StereoFilterChain` (`Linked` / `DualMono`), Welch power-spectrum analyzer, GCC-PHAT delay estimator, target tilt curve, pink noise generator, `DirectFitOptimizer` (fast calibration), and `GeneticOptimizer`.
- `crates/audai-engine` — Host-agnostic RT + BG runtime exposing plain `&mut [&mut [f32]]` / `&[&[f32]]` slice processing, lock-free SPSC audio queue, 30 ms click-free dual-chain crossfader, delay compensation, and JSON `PresetFile` serialization.
- `crates/audai-ui` — Shared `egui` UI (`top_bar`, `filters`, `spectrum`, `history`, `settings`) depending only on `egui` + `audai-engine`.
- `crates/audai-vst3` — Thin `nih_plug` + `nih_plug_egui` VST3 shell with DAW state persistence (`#[persist]`) for learned filter chains.
- `crates/audai-aes67` — Pure-Rust AES67 RTP (L24/L16), SAP/SDP discovery/announcement, PTPv2 Grandmaster monitor, and IPv4 NIC enumeration.
- `crates/audai-app` — Standalone desktop app (`eframe` + `cpal` + `audai-aes67`) supporting On-Device EQ and Pink Noise Calibration across WASAPI, ASIO, CoreAudio, ALSA, and AES67.
- `crates/e2e-test` — Headless end-to-end test suite (Fast Calibration, Dual-Mono + GCC-PHAT Delay + Target Tilt + Shelves, Genetic Algorithm, JSON preset round-trip & pause restore).
- `xtask` — Multi-platform bundler for VST3 and standalone outputs.

## Essential Commands

```bash
# Formatting & strict linting (must pass with 0 warnings)
cargo fmt --all
cargo fmt --all -- --check
cargo lint -- -Dwarnings

# End-to-end test suite
cargo run -p e2e-test --release

# Multi-platform VST3 + Standalone release build
./scripts/build-all.sh --targets linux,windows --release
```

## Engineering Rules

- **Real-time audio safety:** Never allocate, deallocate, lock mutexes, log, or panic on the audio thread (`audai-engine::rt`). Use pre-allocated buffers, lock-free SPSC queues, off-thread recycling, and smooth crossfading.
- **Lint discipline:** `[workspace.lints]` in `Cargo.toml` enforces `clippy::all`, `pedantic`, `nursery`, restriction opt-ins (`pub_use`, `mod_module_files`, `wildcard_enum_match_arm`, `absolute_paths`, `multiple_inherent_impl`, `cognitive_complexity`, etc.), rustc lints, and cargo kebab-case lints. Keep `cargo lint -- -Dwarnings` at 0 warnings.
- **Module layout & naming:** Use modern module files (`foo.rs` + `foo/bar.rs`), never `mod.rs`. Keep package and binary names kebab-case.
