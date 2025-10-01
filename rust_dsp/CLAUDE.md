# Rust DSP Library

Shared digital signal processing library providing common audio utilities for the plugin workspace.

## Overview

The `rust_dsp` crate contains shared DSP functionality used by both the Audai and Hot and Humid plugins. It provides efficient implementations of common audio processing operations.

## Architecture

```
rust_dsp/
├── src/
│   ├── lib.rs      # Core audio utilities (FFT, sine gen, windowing)
│   └── filter.rs   # Digital filter implementations
└── Cargo.toml
```

## Key Components

### Core Utilities (`lib.rs`)
- **FFT Operations**: Efficient real-valued FFT using `realfft`
- **Sine Generation**: High-quality sine wave generation
- **Windowing Functions**: Various window functions for spectral analysis
- **FreqValue Struct**: Frequency domain data representation

### Filter Module (`filter.rs`)
- **Digital Filters**: Various filter implementations
- **Filter Analysis**: Frequency response analysis tools
- **Filter Design**: Utilities for filter coefficient calculation

## Features

- Optimized FFT operations using `realfft` crate
- Thread-safe implementations suitable for real-time audio
- Shared data structures for consistent frequency domain representation
- Comprehensive windowing function support

## API Examples

### FFT Analysis
```rust
use rust_dsp::{perform_fft, FreqValue};

// Perform FFT on audio buffer
let freq_data: Vec<FreqValue> = perform_fft(&audio_samples);
```

### Sine Generation
```rust
use rust_dsp::generate_sine;

// Generate sine wave at specified frequency
let sine_samples = generate_sine(440.0, sample_rate, duration);
```

## Dependencies

- `realfft`: High-performance real-valued FFT
- `num-complex`: Complex number operations
- `num-traits`: Numerical trait abstractions

## Usage in Plugins

Both Audai and Hot and Humid plugins depend on this crate for their core DSP operations:

- **Audai**: Uses FFT analysis and frequency domain utilities for visualization
- **Hot and Humid**: Uses filtering and audio processing utilities for reverb effects

## Performance Considerations

- All operations are optimized for real-time audio processing
- Thread-safe implementations allow concurrent usage
- Memory allocations are minimized in critical audio paths
- Efficient algorithms chosen for low CPU overhead

## Development

```bash
# Build the DSP library
cargo build -p rust_dsp

# Run tests
cargo test -p rust_dsp

# Generate documentation
cargo doc -p rust_dsp --open
```