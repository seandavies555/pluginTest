# System Utilities and Environment

## Operating System: Linux
The project is developed on Linux with WSL2 support.

## Available System Commands
- **git**: Version control (repository is git-enabled)
- **ls**: List directory contents  
- **cd**: Change directories
- **find**: Find files and directories
- **grep**: Search text patterns (prefer ripgrep `rg` when available)
- **cat**: Display file contents
- **head/tail**: Show file beginnings/endings

## Cargo-specific Utilities
```bash
# Workspace-level operations work from project root
cargo check --workspace
cargo build --workspace  
cargo test --workspace

# Individual package operations
cargo build -p audai
cargo build -p hot_and_humid
cargo build -p rust_dsp
```

## Cross-compilation Setup
```bash
# Install required tools
./scripts/install-cargo-deps.sh

# This installs:
# - cargo-deny: Security and license checking
# - cargo-audit: Vulnerability scanning  
# - cargo-xwin: Windows cross-compilation
```

## Plugin Output Locations
- **Bundled plugins**: `target/bundled/<plugin_name>.vst3/`
- **Linux development**: Standard cargo target locations
- **Windows cross-compiled**: `target/x86_64-pc-windows-msvc/`

## Environment Variables
- **XWIN_CACHE_DIR**: Set to "xwin-cache" for Windows cross-compilation
- Standard Rust/Cargo environment variables apply

## IDE Integration Notes
- **rust-analyzer**: Full language server support
- **VSCode**: Configuration in `.vscode/` directory
- **Clippy integration**: Works with standard Rust IDE plugins

## Platform-Specific Notes
- **Windows building**: Uses xwin for cross-compilation from Linux
- **macOS support**: Universal binary bundling available via xtask
- **Plugin testing**: Copy VST3 files to system plugin directories for DAW testing