# Task Completion Checklist

## When completing any development task, run these commands in order:

### 1. Code Quality Checks
```bash
# Check compilation
cargo check --workspace

# Run linting (fix issues before proceeding)
cargo lint

# Auto-fix what clippy can handle
cargo lint_fix
```

### 2. Code Formatting
```bash
# Format all code (uses nightly toolchain)
cargo format
```

### 3. Testing
```bash
# Run all tests
cargo test --workspace
```

### 4. Plugin Bundling (for plugin changes)
```bash
# Bundle affected plugins for testing
cargo xtask bundle audai --release
cargo xtask bundle hot_and_humid --release

# Or bundle all at once
cargo xtask bundle -p audai -p hot_and_humid --release
```

### 5. Security Audit (periodically)
```bash
# Check for security vulnerabilities and license issues
cargo deny check
cargo audit
```

## Critical Notes
- **Always run linting before committing** - the project has strict clippy rules
- **Use release mode for plugin bundling** - debug builds may have performance issues
- **Test plugins in a DAW** after bundling to verify functionality
- **Format code with nightly toolchain** - the project uses rustfmt features requiring nightly
- **Cross-compilation ready** - use `cargo build_windows` for Windows targets

## Common Gotchas
- Some clippy warnings are intentionally allowed for audio/DSP work
- Plugin bundling creates VST3 files in `target/bundled/`
- The xtask command requires building in release mode
- Audio plugins need `cdylib` crate type to work as dynamic libraries