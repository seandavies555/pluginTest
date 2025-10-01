# Code Style and Conventions

## Rust Edition and Linting
- **Edition**: Rust 2024 edition
- **Toolchain**: Nightly (nightly-2025-08-21)
- **License**: MIT for all workspace members
- **Linting**: Comprehensive clippy configuration with pedantic rules enabled

## Code Formatting (rustfmt.toml)
- **Max width**: 100 characters
- **Comment width**: 100 characters with wrapping enabled
- **Brace style**: PreferSameLine
- **Newline style**: Unix
- **Import grouping**: StdExternalCrate with Module granularity
- **Where clauses**: Single line when possible

## Clippy Configuration
**Enabled (warn level):**
- All clippy lints
- Pedantic lint group
- Rust compiler warnings: trivial_casts, unused_lifetimes, unsafe_op_in_unsafe_fn, keyword_idents

**Allowed (for audio/DSP work):**
- Float comparison warnings (float_cmp)
- Cast-related warnings (precision loss, truncation, sign loss, wrap, lossless)
- Missing documentation warnings (missing_errors_doc, missing_panics_doc)
- Wildcard imports
- Transmute operations for audio buffer handling
- Module name repetitions
- Similar names
- Too many lines
- Unused self

## Project-Specific Conventions
- **Plugin Structure**: Plugins implement NIH-plug's `Plugin`, `ClapPlugin`, and `Vst3Plugin` traits
- **Parameters**: Use `#[derive(Params)]` macro for plugin parameters
- **Audio Processing**: Separate modules for DSP logic (rt_thread, ui_thread, bg_thread in audai)
- **Library Type**: Audio plugins use `crate-type = ["cdylib"]`
- **Error Handling**: Generally use unwrap() for initialization (audio plugins)

## Naming Conventions
- **Plugin Names**: CamelCase for types (e.g., `Audai`)
- **Constants**: SCREAMING_SNAKE_CASE (e.g., `TWO_PI`)
- **Functions**: snake_case (e.g., `generate_sine_wave`, `fft_audio`)
- **Modules**: snake_case (e.g., `audio_processor`, `rt_thread`)

## Documentation
- Minimal documentation requirements (missing_*_doc lints disabled)
- Focus on code clarity over extensive documentation
- Comments explaining DSP algorithms and audio processing logic where needed

## Workspace Organization
- Single workspace with members: audai, rust_dsp, xtask
- Workspace-level dependency management for consistency
- Shared linting configuration across all crates