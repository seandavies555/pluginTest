# Suggested Development Commands

## Build Commands
```bash
# Check all workspace members compile
cargo check --workspace

# Build all workspace members
cargo build --workspace

# Build with release optimizations
cargo build --workspace --release

# Cross-compile for Windows (requires cargo-xwin)
cargo build_windows --workspace
```

## Plugin Bundling (Primary workflow)
```bash
# Bundle a plugin for distribution (creates VST3)
cargo xtask bundle audai [--release]
cargo xtask bundle hot_and_humid [--release]

# Bundle multiple plugins at once
cargo xtask bundle -p audai -p hot_and_humid [--release]

# Bundle universal binary (macOS only)
cargo xtask bundle-universal <package> [--release]
```

## Code Quality & Maintenance
```bash
# Run clippy linting
cargo lint

# Auto-fix clippy warnings
cargo lint_fix

# Format code (uses nightly toolchain)
cargo format

# Run tests
cargo test --workspace
```

## Security & Dependencies
```bash
# Install required cargo tools
./scripts/install-cargo-deps.sh

# Security auditing
cargo deny check
cargo audit
```

## Plugin Development Workflow
1. Edit plugin code in `audai/` or `hot_and_humid/`
2. Edit shared DSP code in `rust_dsp/`
3. Test compilation: `cargo check --workspace`
4. Run linter: `cargo lint`
5. Format code: `cargo format` 
6. Bundle plugin: `cargo xtask bundle <plugin_name> --release`
7. Test plugin in DAW