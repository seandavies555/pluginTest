# Audai Audio Plugin

## Building from Source

### Prerequisites

#### All Platforms
- Rust toolchain (latest stable)
- Git

Install Rust from [rustup.rs](https://rustup.rs/)

#### Linux
```bash
./scripts/install-deps.sh
```

#### macOS
Xcode Command Line Tools:
```bash
xcode-select --install
```

#### Windows
Visual Studio Build Tools with C++ development tools installed.

### Build Instructions

#### Linux and macOS

1. Clone the repository:
```bash
git clone <repository-url>
cd pluginTest
```

2. Install cargo dependencies:
```bash
./scripts/install-cargo-deps.sh
```

3. Build the plugin:
```bash
cargo xtask bundle audai --release
```

4. The VST3 plugin will be located at:
   - Linux: `target/bundled/audai.vst3`
   - macOS: `target/bundled/audai.vst3`

#### Windows

1. Clone the repository:
```bash
git clone <repository-url>
cd pluginTest
```

2. Install cargo-bundler:
```bash
cargo install cargo-bundler
```

3. Build the plugin:
```bash
cargo xtask bundle audai --release
```

4. The VST3 plugin will be located at:
   - `target\bundled\audai.vst3`

### Installing the Plugin

#### Linux
Copy the VST3 bundle to:
```bash
~/.vst3/
```

#### macOS
Copy the VST3 bundle to:
```bash
~/Library/Audio/Plug-Ins/VST3/
```

#### Windows
Copy the VST3 bundle to:
```
C:\Program Files\Common Files\VST3\
```
