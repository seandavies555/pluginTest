use nih_plug::prelude::nih_export_standalone;

use gain_egui::Gain;

fn main() {
    nih_export_standalone::<Gain>();
}
