use nih_plug::prelude::*;

pub struct AudioProcessor {
    /// Current audio io layout.
    _audio_io_layout: AudioIOLayout,

    /// Current buffer config.
    _buffer_config: BufferConfig,
}

impl AudioProcessor {
    /// Create a new `AudioProcessor`.
    pub fn new(audio_io_layout: AudioIOLayout, buffer_config: BufferConfig) -> Self {
        Self { _audio_io_layout: audio_io_layout, _buffer_config: buffer_config }
    }

    /// Supply audio to the audio processor.
    pub fn supply_audio(&mut self, _audio: &mut Buffer) {}
}
