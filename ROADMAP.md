# Audai Plugin - Roadmap

This document outlines planned features, improvements, and future directions for the Audai audio analysis and filter optimization plugin.

## Current Status

The plugin currently provides:
- Real-time STF (Short-Time Fourier) analysis with frequency visualization
- Genetic algorithm-based filter chain optimization
- Web-based UI with interactive graph display
- Filter chain visualization and parameter display
- Bypass and pause evolution controls

## Planned Features

### Genetic Algorithm Improvements
- Configurable GA parameters (population size, mutation rate, etc.)
- Real-time fitness visualization
- Generation history tracking and replay

### Audio Analysis Enhancements
- Multiple window functions for FFT analysis
- Adjustable FFT size and overlap
- User-configurable delay time for time-aligning aux inputs with main inputs
- User-configurable number of aux inputs

### Export and Documentation
- Export filter coefficients (CSV, JSON)
- Export frequency response plots (PNG, SVG)

### Performance Optimizations
- SIMD optimizations for filter processing
- Reduced memory allocations in RT thread

### UI/UX Improvements
- Tooltips and help system

### Advanced Features
- Multi-band optimization (separate GA per frequency band)
- Dynamic filter adaptation based on input signal characteristics
- A/B comparison mode for filter chains
- Integration with external target curve sources

### Code Quality
- Add comprehensive unit tests for DSP functions
- Integration tests for genetic algorithm convergence
- UI component testing
- Error handling improvements throughout codebase

### Architecture
- Decouple filter taps from chains - chains should only contain filter designs, not computed taps. Filter taps should only exist in the RT thread where audio is processed, reducing memory overhead and simplifying chain serialization/deserialization
- Make filter_zone constants into user-configurable parameters. Need to determine which parameters can be changed during algorithm evolution and which require restarting the algorithm (e.g., population size likely requires restart, while mutation rate might be adjustable on-the-fly)

### Documentation
- API documentation for rust_dsp library
- Architecture diagrams for multi-threaded design
- Tutorial for adding new filter types
- Contributing guidelines

### Build System
- Automated CI/CD pipeline
- Cross-platform testing (Linux, macOS, Windows)
- Binary distribution via GitHub releases
- Installer creation for plugin formats

### Future Directions
- Machine learning-based filter optimization
- Standalone application version

## Contributing

For feature requests or suggestions, please open an issue or pull request on the GitHub repository.

---

**Last Updated**: 2025-10-01
