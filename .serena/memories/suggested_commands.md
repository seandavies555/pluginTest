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
# Bundle the plugin for distribution (creates VST3)
cargo xtask bundle audai [--release]

# Bundle universal binary (macOS only)
cargo xtask bundle-universal audai [--release]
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

# Test specific package
cargo test -p rust_dsp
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
1. Edit plugin code in `audai/`
2. Edit shared DSP code in `rust_dsp/`
3. Test compilation: `cargo check --workspace`
4. Run linter: `cargo lint`
5. Format code: `cargo format` 
6. Bundle plugin: `cargo xtask bundle audai --release`
7. Test plugin in DAW

## Package-specific Commands
```bash
# Build individual packages
cargo build -p audai
cargo build -p rust_dsp
cargo build -p xtask

# Test individual packages
cargo test -p rust_dsp
cargo test -p audai
```