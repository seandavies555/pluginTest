# Potential Improvements

This document outlines potential improvements for the audio plugin workspace based on code analysis and best practices for audio plugin development.

## High Priority

### 1. Remove Unused bundler.toml Entry
**Issue**: `bundler.toml` contains an `[audai2]` section that doesn't correspond to any workspace member.

**Current State**:
```toml
[audai2]
name = "Audai2"
```

**Recommendation**: Remove this section or create the corresponding plugin if it's a planned feature.

**Impact**: Low effort, prevents confusion and potential build issues.

---

### 2. Remove or Document rust_dsp main.rs
**Issue**: The `rust_dsp` crate is a library but contains a `main.rs` file.

**Current State**: `rust_dsp/src/main.rs` exists but purpose is unclear.

**Recommendation**: Either:
- Remove it if unused
- Move to `examples/` directory if it's for demonstration
- Document its purpose if it's for testing/development

**Impact**: Low effort, improves code clarity and crate structure.

---

## Code Quality

### 4. Add Comprehensive Testing
**Current State**: Only `rust_dsp/src/filter/tests.rs` contains tests.

**Recommendation**:
- Add unit tests for all DSP functions in `rust_dsp`
- Add integration tests for audio processing pipelines
- Add property-based tests for filter stability
- Test parameter ranges and edge cases
- Add smoke tests for plugin loading

**Example Structure**:
```rust
// rust_dsp/src/lib.rs
#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_fft_audio_roundtrip() {
        // Test FFT -> IFFT returns original signal
    }

    #[test]
    fn test_sine_generation_frequency() {
        // Verify generated sine has correct frequency
    }
}

// audai/tests/integration_test.rs
#[test]
fn test_plugin_initialization() {
    // Test plugin can be created and initialized
}
```

**Impact**: High value, prevents regressions and ensures correctness.

---

### 5. Add Benchmarks for DSP Operations
**Recommendation**: Add criterion benchmarks for performance-critical operations.

**Example** (`rust_dsp/benches/fft_bench.rs`):
```rust
use criterion::{black_box, criterion_group, criterion_main, Criterion};
use rust_dsp::fft_audio;

fn fft_benchmark(c: &mut Criterion) {
    let samples: Vec<f32> = vec![0.0; 2048];

    c.bench_function("fft_audio_2048", |b| {
        b.iter(|| fft_audio(black_box(&samples)))
    });
}

criterion_group!(benches, fft_benchmark);
criterion_main!(benches);
```

**Impact**: Medium effort, helps identify performance bottlenecks.

---

### 6. Improve Error Handling in xtask
**Current State**: Build errors may not be user-friendly.

**Recommendation**:
- Add colored output for errors/warnings
- Provide actionable error messages
- Add `--verbose` flag for detailed output
- Validate bundler.toml before building

**Impact**: Medium effort, improves developer experience.

---

## CI/CD & Automation

### 7. Add GitHub Actions Workflows
**Current State**: No `.github/workflows/` directory.

**Recommendation**: Add CI workflows for:

**`.github/workflows/ci.yml`**:
```yaml
name: CI

on: [push, pull_request]

jobs:
  test:
    runs-on: ubuntu-latest
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@nightly-2025-08-21
      - run: cargo check --workspace
      - run: cargo test --workspace
      - run: cargo lint

  build:
    strategy:
      matrix:
        os: [ubuntu-latest, macos-latest, windows-latest]
    runs-on: ${{ matrix.os }}
    steps:
      - uses: actions/checkout@v4
      - uses: dtolnay/rust-toolchain@nightly-2025-08-21
      - run: cargo build --workspace --release
      - run: cargo xtask bundle audai --release
      - uses: actions/upload-artifact@v4
        with:
          name: vst3-${{ matrix.os }}
          path: target/bundled/*.vst3
```

**`.github/workflows/release.yml`**:
- Automated releases when tagged
- Cross-platform VST3 bundles
- Changelog generation

**Impact**: High value, ensures code quality and enables automated releases.

---

### 8. Add Pre-commit Hooks
**Recommendation**: Add git hooks for code quality.

**`.git/hooks/pre-commit`** (or use `pre-commit` framework):
```bash
#!/bin/bash
cargo format --check || exit 1
cargo lint || exit 1
cargo test --workspace || exit 1
```

**Impact**: Low effort, prevents committing broken/unformatted code.

---

## Documentation

### 9. Expand README.md
**Current State**: README is minimal, focuses only on building.

**Recommendation**: Add sections for:
- Project overview and goals
- Architecture explanation with diagrams
- Plugin feature descriptions
- Development workflow
- Contributing guidelines
- Troubleshooting common issues
- Screenshots/demos of plugins

**Impact**: Medium effort, helps onboard new developers.

---

### 10. Add API Documentation
**Recommendation**: Write rustdoc comments for public APIs.

**Example**:
```rust
/// Performs real-valued FFT on audio samples.
///
/// # Arguments
/// * `samples` - Audio samples in time domain
///
/// # Returns
/// Vector of `FreqValue` representing frequency domain data
///
/// # Example
/// ```
/// use rust_dsp::fft_audio;
/// let samples = vec![0.0; 1024];
/// let freq_data = fft_audio(&samples);
/// ```
pub fn fft_audio(samples: &[f32]) -> Vec<FreqValue> {
    // ...
}
```

**Impact**: Medium effort, makes library easier to use.

---

### 11. Add Examples Directory
**Recommendation**: Create `examples/` with standalone examples.

**Example Structure**:
```
rust_dsp/examples/
├── fft_demo.rs           # Demonstrates FFT usage
├── filter_design.rs      # Shows filter design workflow
└── sine_generation.rs    # Sine wave generation examples
```

**Impact**: Low effort, helps users understand API usage.

---

## Architecture & Design

### 12. Extract Web UI to Separate Crate
**Current State**: `audai/src/gui.html` is embedded in plugin code.

**Recommendation**: Consider separating web UI:
```
audai_ui/
├── src/
│   ├── index.html
│   ├── App.tsx          # React components
│   ├── components/
│   └── ...
├── dist/                 # Built assets
└── package.json
```

**Benefits**:
- Easier to develop and test UI separately
- Can use modern web dev tools (Vite, TypeScript, etc.)
- Better separation of concerns

**Impact**: High effort, improves maintainability for complex UIs.

---

### 13. Add Preset System
**Recommendation**: Implement plugin preset saving/loading.

**Features**:
- Save/load presets to JSON
- Factory presets shipped with plugin
- Preset browser in UI
- NIH-plug state serialization integration

**Example Structure**:
```rust
// Shared preset system in rust_dsp
pub struct PresetManager {
    presets: Vec<Preset>,
}

impl PresetManager {
    pub fn load_preset(&mut self, name: &str) -> Result<Preset> { /* ... */ }
    pub fn save_preset(&self, preset: &Preset) -> Result<()> { /* ... */ }
}
```

**Impact**: High effort, adds significant user value.

---

### 14. Improve Thread Communication Abstractions
**Current State**: Manual channel management in audai.

**Recommendation**: Create abstraction for RT-safe communication:
```rust
// rust_dsp/src/threading.rs
pub struct RtChannel<T> {
    sender: Sender<T>,
    receiver: Receiver<T>,
}

impl<T> RtChannel<T> {
    /// Send from RT thread (non-blocking)
    pub fn try_send_rt(&self, value: T) -> bool { /* ... */ }

    /// Receive from UI thread (non-blocking)
    pub fn try_recv_ui(&self) -> Option<T> { /* ... */ }
}
```

**Impact**: Medium effort, improves code reusability and safety.

---

## Performance

### 15. Add SIMD Optimizations
**Recommendation**: Use portable SIMD for hot paths.

**Example**:
```rust
use std::simd::{f32x4, SimdFloat};

pub fn apply_gain_simd(buffer: &mut [f32], gain: f32) {
    let gain_vec = f32x4::splat(gain);

    for chunk in buffer.chunks_exact_mut(4) {
        let samples = f32x4::from_slice(chunk);
        let result = samples * gain_vec;
        result.copy_to_slice(chunk);
    }

    // Handle remainder
}
```

**Impact**: Medium effort, can significantly improve performance.

---

### 16. Profile and Optimize FFT Usage
**Recommendation**:
- Profile FFT performance with different sizes
- Consider caching FFT plan/workspace
- Explore alternative FFT libraries (compare with RustFFT)
- Optimize buffer allocation patterns

**Tools**: `cargo flamegraph`, `perf`, `Instruments` (macOS)

**Impact**: Medium effort, could reduce CPU usage.

---

## Dependencies & Configuration

### 17. Add deny.toml Configuration
**Current State**: `deny.toml` exists but content unknown.

**Recommendation**: Configure cargo-deny for:
- License compatibility checking
- Security vulnerability scanning
- Duplicate dependency detection
- Banned crates list

**Example**:
```toml
[licenses]
unlicensed = "deny"
allow = ["MIT", "Apache-2.0", "BSD-3-Clause"]

[advisories]
vulnerability = "deny"
unmaintained = "warn"
```

**Impact**: Low effort, improves supply chain security.

---

### 18. Update Nightly Toolchain
**Current State**: Pinned to `nightly-2025-08-21` (future date, likely typo).

**Issue**: This date is in the future (should be 2024).

**Recommendation**:
- Fix to `nightly-2024-08-21` or later stable-compatible nightly
- Document why nightly is required
- Consider migrating to stable Rust if possible
- Regularly update nightly version

**Impact**: Low effort, fixes potential toolchain issues.

---

### 19. Add Dependency Version Policies
**Recommendation**: Document and enforce dependency policies:
- Use workspace dependencies for all shared deps (already done well)
- Regular dependency updates via Dependabot
- Security audit schedule
- Pin major versions, allow minor/patch updates

**Impact**: Low effort, improves maintenance.

---

## Developer Experience

### 20. Add Development Container
**Recommendation**: Add `.devcontainer/devcontainer.json` for VS Code.

**Benefits**:
- Consistent development environment
- Pre-configured tools and extensions
- Easy onboarding for new contributors

**Example**:
```json
{
  "name": "Audio Plugin Dev",
  "image": "mcr.microsoft.com/devcontainers/rust:1-bookworm",
  "features": {
    "ghcr.io/devcontainers/features/rust:1": {
      "toolchain": "nightly-2024-08-21"
    }
  },
  "customizations": {
    "vscode": {
      "extensions": [
        "rust-lang.rust-analyzer",
        "vadimcn.vscode-lldb"
      ]
    }
  }
}
```

**Impact**: Low effort, improves onboarding.

---

### 21. Improve Build Scripts
**Current State**: Multiple scripts in `scripts/` directory.

**Recommendation**:
- Consolidate to fewer, more robust scripts
- Add error checking and user feedback
- Make scripts idempotent
- Add `--help` flags
- Consider replacing with Makefile or `just` commands

**Example** (using `just`):
```justfile
# justfile
default: check

check:
    cargo check --workspace

build:
    cargo build --workspace --release

bundle: build
    cargo xtask bundle audai --release

test:
    cargo test --workspace

lint:
    cargo lint
    cargo format --check

fix:
    cargo lint_fix
    cargo format
```

**Impact**: Low effort, improves developer experience.

---

### 22. Add VSCode Tasks and Launch Configs
**Recommendation**: Add `.vscode/tasks.json` and `.vscode/launch.json`.

**Example** (`.vscode/tasks.json`):
```json
{
  "version": "2.0.0",
  "tasks": [
    {
      "label": "cargo check",
      "type": "shell",
      "command": "cargo check --workspace",
      "group": "build"
    },
    {
      "label": "bundle plugin",
      "type": "shell",
      "command": "cargo xtask bundle audai --release",
      "group": "build"
    }
  ]
}
```

**Impact**: Low effort, improves IDE integration.

---

## Features & Functionality

### 23. Add Plugin Validation Tests
**Recommendation**: Test plugin compliance with VST3/CLAP specs.

**Tools**:
- VST3 SDK validator
- CLAP validator
- pluginval (https://github.com/Tracktion/pluginval)

**Integration**:
```bash
# Add to CI
pluginval --validate target/bundled/audai.vst3
```

**Impact**: Medium effort, ensures compatibility.

---

### 24. Add CLAP-specific Features
**Recommendation**: Take advantage of CLAP format capabilities:
- Note ports for MIDI input
- Audio ports configuration
- Parameter modulation
- State extensions
- GUI resize support

**Impact**: Medium effort, provides better CLAP integration.

---

### 25. Add Logging and Diagnostics
**Recommendation**: Implement proper logging system.

**Example**:
```rust
// Use env_logger or tracing
use tracing::{info, warn, error, debug};

impl Plugin for Audai {
    fn initialize(&mut self, ...) -> bool {
        info!("Initializing Audai plugin");
        debug!("Sample rate: {}, buffer size: {}", audio_io_layout, buffer_config);
        // ...
    }
}
```

**Benefits**:
- Debug issues in DAWs
- Performance profiling
- User support

**Impact**: Low effort, significantly helps debugging.

---

## Security & Robustness

### 26. Add Input Validation
**Recommendation**: Validate all external inputs (parameters, audio buffers).

**Example**:
```rust
pub fn process(&mut self, buffer: &mut Buffer) -> ProcessStatus {
    // Validate buffer
    if buffer.samples() == 0 {
        warn!("Empty buffer received");
        return ProcessStatus::Normal;
    }

    // Validate for NaN/Inf
    for sample in buffer.iter_samples() {
        if !sample.is_finite() {
            warn!("Non-finite sample detected");
            return ProcessStatus::Error("Invalid audio data");
        }
    }

    // Process...
}
```

**Impact**: Low effort, improves robustness.

---

### 27. Add Crash Recovery
**Recommendation**: Implement graceful error handling for plugin crashes.

**Features**:
- Save state periodically
- Detect infinite loops/hangs
- Watchdog timer for RT thread
- Safe initialization/cleanup

**Impact**: Medium effort, improves user experience.

---

## Cross-Platform

### 28. Test on All Target Platforms
**Recommendation**: Regular testing on Linux, macOS (Intel + ARM), and Windows.

**Automation**: Use CI with real hardware or VMs for each platform.

**Impact**: Medium effort, ensures compatibility.

---

### 29. Add Platform-Specific Optimizations
**Recommendation**: Use platform features where beneficial:
- macOS: Accelerate framework for DSP
- Windows: WASAPI-specific features
- Linux: JACK/Pipewire integration testing

**Impact**: High effort, provides best experience per platform.

---

## Summary of Priority Improvements

### Immediate (High Priority, Low Effort)
1. Remove unused `bundler.toml` entry
2. Remove or document `rust_dsp/src/main.rs`
3. Fix nightly toolchain date
4. Add basic CI/CD workflow
5. Add logging/diagnostics

### Short-term (High Value, Medium Effort)
1. Add comprehensive testing
2. Add preset system
3. Improve documentation
4. Add plugin validation tests
5. Add more DSP features to audai

### Long-term (High Impact, High Effort)
1. Extract web UI to separate crate
2. Add SIMD optimizations
3. Implement advanced CLAP features
4. Add development container
5. Add comprehensive examples

---

## Conclusion

This workspace has a solid foundation with good practices like workspace dependencies, custom bundler, and multi-threaded architecture for the audai plugin. The suggested improvements focus on:

1. **Improving code quality** (testing, documentation)
2. **Enhancing developer experience** (CI/CD, tooling)
3. **Adding user value** (presets, expanded features)
4. **Ensuring robustness** (validation, error handling)
5. **Performance optimization** (SIMD, profiling)

Prioritize based on project goals and available resources. Many low-effort improvements provide significant value and could be tackled first.
