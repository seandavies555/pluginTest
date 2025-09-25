# Audai Plugin React UI

This directory contains the React TypeScript UI for the Audai plugin. The UI is built using modern web technologies and bundled into a single HTML file that gets embedded into the Rust plugin.

## Technology Stack

- **React 18** - Modern React with hooks
- **TypeScript** - Type-safe JavaScript
- **Webpack 5** - Module bundler with custom inline plugin
- **HTML5 Canvas** - For high-performance graph rendering

## Project Structure

```
ui/
├── src/
│   ├── components/
│   │   ├── StfGraph.tsx      # STF data visualization component
│   │   └── Controls.tsx      # Plugin parameter controls
│   ├── types.ts              # TypeScript type definitions
│   ├── App.tsx               # Main React application
│   └── index.tsx             # React app entry point
├── public/
│   └── index.html            # HTML template
├── dist/
│   └── gui.html              # Built output (single HTML file)
├── package.json              # Node.js dependencies
├── webpack.config.js         # Webpack build configuration
├── tsconfig.json             # TypeScript configuration
├── build.sh                  # Build script
└── README.md                 # This file
```

## Development Workflow

### Initial Setup

```bash
cd ui
npm install
```

### Development Build

```bash
npm run dev    # Watch mode for development
npm run serve  # Development server (optional)
```

### Production Build

```bash
npm run build
# This creates dist/gui.html - a single HTML file with all JS/CSS inlined
```

### Integration with Rust Plugin

```bash
# From the audai root directory
./build-ui.sh
# This builds the React UI and copies it to src/gui.html, then builds the Rust plugin
```

## Key Features

### STF Graph Component

- **Logarithmic frequency axis** (20Hz - 20kHz)
- **Linear dB amplitude axis** (-20dB to +10dB)
- **Real-time data updates** via WebView bridge
- **Professional grid with labels**
- **High-performance Canvas rendering**

### Plugin Integration

- **Bidirectional communication** with Rust plugin
- **Parameter synchronization** (gain control)
- **Window resizing support**
- **Real-time STF data visualization**

### Build System

- **Single HTML output** - Everything inlined for easy embedding
- **TypeScript compilation** with strict type checking
- **Production optimization** - Minified and optimized
- **Custom webpack plugin** for inlining all assets

## Communication Protocol

The UI communicates with the Rust plugin using a JSON-based message protocol:

### Messages from Plugin to UI

```typescript
// Parameter changes
{
  type: "param_change",
  param: "gain",
  value: 0.5,
  text: "6.0 dB"
}

// Window size updates
{
  type: "set_size",
  width: 800,
  height: 600
}

// STF data updates
{
  type: "stf_data",
  points: [[freq1, value1], [freq2, value2], ...]
}
```

### Messages from UI to Plugin

```typescript
// Parameter changes
{
  type: "SetGain",
  value: 0.5
}

// Window resizing
{
  type: "SetSize",
  width: 800,
  height: 600
}

// Initialization
{
  type: "Init"
}
```

## Architecture Notes

### WebView Bridge

The UI uses the `nih_plug_webview` framework's built-in communication system:

- `window.sendToPlugin(action)` - Send messages to Rust
- `window.onPluginMessage = handler` - Receive messages from Rust

### State Management

- React hooks for local UI state
- Direct parameter synchronization with plugin
- Real-time data updates without state management overhead

### Performance

- Canvas-based rendering for smooth 60fps graph updates
- Efficient data structures for STF visualization
- Minimal re-renders through React optimization

## Customization

### Adding New Components

1. Create component in `src/components/`
2. Add to `App.tsx`
3. Update types in `types.ts` if needed
4. Rebuild with `npm run build`

### Modifying the Graph

The `StfGraph` component can be customized:

- Change frequency range in `freqToX` function
- Modify dB range in `dbToY` function
- Update grid lines and labels
- Change colors and styling

### Adding New Parameters

1. Update `types.ts` with new action/message types
2. Add UI controls in `Controls.tsx` or new component
3. Update Rust side in `editor.rs` to handle new actions

## Troubleshooting

### Build Issues

- Ensure Node.js 16+ is installed
- Run `npm install` to update dependencies
- Check TypeScript errors with `npm run build`

### Communication Issues

- Check browser console for JavaScript errors
- Verify message types match between TypeScript and Rust
- Use `console.log` in development builds for debugging

### Performance Issues

- Profile with React DevTools
- Check Canvas rendering performance
- Monitor WebView memory usage
