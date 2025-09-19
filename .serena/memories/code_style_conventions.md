# Code Style and Conventions

## Rust Edition and Linting
- **Edition**: Rust 2024 edition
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
- Rust compiler warnings: trivial_casts, unused_lifetimes, unsafe_op_in_unsafe_fn

**Allowed (for audio/DSP work):**
- Float comparison warnings (float_cmp)
- Cast-related warnings (precision loss, truncation, sign loss)
- Missing documentation warnings
- Wildcard imports
- Transmute operations for audio buffer handling

## Project-Specific Conventions
- **Plugin Structure**: All plugins implement NIH-plug's `Plugin` trait
- **Parameters**: Use `#[derive(Params)]` macro for plugin parameters
- **Audio Processing**: Separate `AudioProcessor` modules for DSP logic
- **Library Type**: Audio plugins use `crate-type = ["cdylib"]`
- **UI**: egui-based interfaces with EguiState persistence
- **Error Handling**: Generally use unwrap() for initialization (audio plugins)

## Naming Conventions
- **Plugin Names**: CamelCase for types (e.g., `Audai`, `HotAndHumid`)
- **Constants**: SCREAMING_SNAKE_CASE (e.g., `TWO_PI`)
- **Functions**: snake_case (e.g., `generate_sine_wave`)
- **Modules**: snake_case (e.g., `audio_processor`)

## Documentation
- Minimal documentation requirements (missing_*_doc lints disabled)
- Focus on code clarity over extensive documentation
- Comments explaining DSP algorithms and audio processing logic