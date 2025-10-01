# NIH-plug WebView Integration

Web view components for integrating web-based UIs into NIH-plug audio plugins.

## Overview

The `nih_plug_webview` crate provides utilities for embedding web-based user interfaces into audio plugins. This allows for more complex and interactive visualizations that might be difficult to achieve with native GUI frameworks alone.

## Architecture

```
nih_plug_webview/
├── src/
│   ├── lib.rs      # Core web view integration utilities
│   └── script.js   # JavaScript utilities for plugin communication
└── Cargo.toml
```

## Key Components

### Core Library (`lib.rs`)
- Web view initialization and management
- Plugin-to-web communication bridge
- Event handling for web view interactions
- Integration with NIH-plug plugin lifecycle

### JavaScript Utilities (`script.js`)
- Client-side communication with plugin
- Graph rendering utilities
- Real-time data visualization helpers
- DOM manipulation and event handling

## Features

- Seamless integration with NIH-plug plugins
- Bidirectional communication between plugin and web content
- Real-time data streaming to web visualizations
- Cross-platform web view support

## Usage in Plugins

### Integration Example
The Audai plugin uses this crate for advanced frequency visualization:

```rust
// Initialize web view component
let webview = create_plugin_webview(window_handle);

// Send data to web view
webview.send_message(json!({
    "type": "stf_data",
    "points": frequency_points
}));
```

### JavaScript Integration
```javascript
// Receive data from plugin
window.addEventListener('plugin_message', (event) => {
    if (event.data.type === 'stf_data') {
        updateGraph(event.data.points);
    }
});
```

## Technical Details

### Communication Protocol
- JSON-based message passing between plugin and web view
- Event-driven architecture for real-time updates
- Type-safe message handling with Rust serialization

### Performance
- Optimized for real-time audio applications
- Minimal overhead for data transfer
- Efficient rendering of complex visualizations

## Development

```bash
# Build the web view integration
cargo build -p nih_plug_webview

# Run tests
cargo test -p nih_plug_webview
```

## Dependencies

- Web view runtime libraries (platform-specific)
- JSON serialization support
- Integration with NIH-plug core framework

## Platform Support

- Cross-platform compatibility
- Native web view integration on each platform
- Consistent API across different operating systems