// Audai: a phase rotation plugin
// Copyright (C) 2021-2024 Robbert van der Helm
//
// This program is free software: you can redistribute it and/or modify
// it under the terms of the GNU General Public License as published by
// the Free Software Foundation, either version 3 of the License, or
// (at your option) any later version.
//
// This program is distributed in the hope that it will be useful,
// but WITHOUT ANY WARRANTY; without even the implied warranty of
// MERCHANTABILITY or FITNESS FOR A PARTICULAR PURPOSE.  See the
// GNU General Public License for more details.
//
// You should have received a copy of the GNU General Public License
// along with this program.  If not, see <https://www.gnu.org/licenses/>.

use std::sync::{Arc, Mutex};

use nih_plug::prelude::FloatRange;
use nih_plug_vizia::vizia::prelude::*;
use nih_plug_vizia::vizia::vg;
use rust_dsp::FreqValue;

/// A very abstract spectrum analyzer. This draws the magnitude spectrum's bins as vertical lines
/// with the same distribution as the filter frequency parameter..
pub struct SpectrumAnalyzer {
    spectrum: Arc<Mutex<triple_buffer::Output<Vec<FreqValue>>>>,

    /// The same range as that used by the filter frequency parameter. We'll use this to make sure
    /// we draw the spectrum analyzer's ticks at locations that match the frequency parameter
    /// linked to the X-Y pad's X-axis.
    frequency_range: FloatRange,
}

impl SpectrumAnalyzer {
    /// Creates a new [`SpectrumAnalyzer`]. The uses custom drawing.
    pub fn new<LSpectrum>(cx: &mut Context, spectrum: LSpectrum) -> Handle<'_, Self>
    where LSpectrum: Lens<Target = Arc<Mutex<triple_buffer::Output<Vec<FreqValue>>>>> {
        let frequency_range = FloatRange::Skewed {
            min: 20.0, // This must never reach 0
            max: 20_000.0,
            factor: FloatRange::skew_factor(-2.5),
        };

        Self { spectrum: spectrum.get(cx), frequency_range }.build(
            cx,
            // This is an otherwise empty element only used for custom drawing
            |_cx| (),
        )
    }
}

impl View for SpectrumAnalyzer {
    fn element(&self) -> Option<&'static str> {
        Some("spectrum-analyzer")
    }

    fn draw(&self, cx: &mut DrawContext, canvas: &mut Canvas) {
        let bounds = cx.bounds();
        if bounds.w == 0.0 || bounds.h == 0.0 {
            return;
        }

        // This spectrum buffer is written to at the end of the process function when the editor is
        // open
        let mut spectrum = self.spectrum.lock().unwrap();
        let spectrum = spectrum.read();

        // This skips background and border drawing
        // NOTE: We could do the same thing like in Spectral Compressor and draw part of this
        //       spectrum analyzer as a single mesh but for whatever erason the aliasing/moire
        //       pattern here doesn't look nearly as bad.
        let line_width = cx.scale_factor() * 1.5;
        let paint = vg::Paint::color(cx.font_color().into()).with_line_width(line_width);
        let mut path = vg::Path::new();

        let step = 1.0 / spectrum.len() as f32;
        for (i, freqvalue) in spectrum.iter().enumerate() {
            let t = step * i as f32;
            if t <= 0.0 || t >= 1.0 {
                continue;
            }

            let magnitude = freqvalue.value;

            // Scale this so that 1.0/0 dBFS magnitude is at 80% of the height, the bars begin at
            // -80 dBFS, and that the scaling is linear

            let height = ((magnitude + 80.0) / 100.0).clamp(0.0, 1.0);

            path.move_to(bounds.x + (bounds.w * t), bounds.y + (bounds.h * (1.0 - height as f32)));
            path.line_to(bounds.x + (bounds.w * t), bounds.y + bounds.h);
        }

        canvas.stroke_path(&path, &paint);
    }
}
