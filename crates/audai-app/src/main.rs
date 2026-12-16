mod audio_io;

use audai_dsp::chain::StereoFilterChain;
use audai_engine::config::{EngineConfig, PresetFile};
use audai_engine::state::{EngineCommand, EngineShared, UiSnapshot};
use audai_ui::{
    AudaiUiState, COLOR_BORDER, COLOR_GREEN, COLOR_PANEL, COLOR_RED, COLOR_TEXT, COLOR_TEXT_MUTED,
    UiCommand, configure_theme, draw_audai_ui,
};
use audio_io::{ActiveAudioSession, AudioDeviceInventory, StandaloneAudioMode};
use eframe::glow::Context as GlowContext;
use eframe::{CreationContext, NativeOptions};
use egui::{
    CentralPanel, ComboBox, CornerRadius, Frame, Margin, RichText, Stroke, Vec2, ViewportBuilder,
};
use rfd::FileDialog;
use serde::{Deserialize, Serialize};
use std::env;
use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
struct PersistedAppState {
    config: EngineConfig,
    audio_mode: StandaloneAudioMode,
    output_device: Option<String>,
    mic_device: Option<String>,
    ref_device: Option<String>,
    learned_chain: Option<StereoFilterChain>,
}

fn state_file_path() -> Option<PathBuf> {
    let base = env::var_os("APPDATA")
        .or_else(|| env::var_os("XDG_CONFIG_HOME"))
        .map(PathBuf::from)
        .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("audai").join("state.json"))
}

fn load_app_state() -> PersistedAppState {
    state_file_path()
        .and_then(|p| fs::read_to_string(p).ok())
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

fn save_app_state(state: &PersistedAppState) {
    if let Some(path) = state_file_path() {
        if let Some(parent) = path.parent() {
            let _ = fs::create_dir_all(parent);
        }
        if let Ok(json) = serde_json::to_string_pretty(state) {
            let _ = fs::write(path, json);
        }
    }
}

struct AudaiStandaloneApp {
    shared: Arc<EngineShared>,
    ui_state: AudaiUiState,
    inventory: AudioDeviceInventory,
    audio_mode: StandaloneAudioMode,
    output_device: Option<String>,
    mic_device: Option<String>,
    ref_device: Option<String>,
    learned_chain: Option<StereoFilterChain>,
    session: Option<ActiveAudioSession>,
}

impl AudaiStandaloneApp {
    fn new(cc: &CreationContext<'_>) -> Self {
        configure_theme(&cc.egui_ctx);
        let persisted = load_app_state();
        let inventory = AudioDeviceInventory::scan();

        let output_device = persisted.output_device.or_else(|| inventory.outputs.first().cloned());
        let mic_device = persisted.mic_device.or_else(|| inventory.inputs.first().cloned());
        let ref_device = persisted.ref_device.or_else(|| inventory.inputs.first().cloned());
        let shared = EngineShared::new(persisted.config);

        Self {
            shared,
            ui_state: AudaiUiState::default(),
            inventory,
            audio_mode: persisted.audio_mode,
            output_device,
            mic_device,
            ref_device,
            learned_chain: persisted.learned_chain,
            session: None,
        }
    }

    fn start_audio(&mut self) {
        self.session = None;
        match ActiveAudioSession::start(
            self.audio_mode,
            self.output_device.as_deref(),
            self.mic_device.as_deref(),
            self.ref_device.as_deref(),
            self.shared.clone(),
            self.learned_chain.clone(),
        ) {
            Ok(session) => {
                self.ui_state.status_banner =
                    Some(format!("Audio running at {:.0} Hz", session.sample_rate));
                self.session = Some(session);
            }
            Err(err) => {
                self.ui_state.status_banner = Some(format!("Audio start failed: {err}"));
            }
        }
    }

    fn stop_audio(&mut self) {
        self.session = None;
        self.ui_state.status_banner = Some("Audio stopped".to_owned());
    }

    fn persist_now(&self) {
        save_app_state(&PersistedAppState {
            config: self.shared.config(),
            audio_mode: self.audio_mode,
            output_device: self.output_device.clone(),
            mic_device: self.mic_device.clone(),
            ref_device: self.ref_device.clone(),
            learned_chain: self.learned_chain.clone(),
        });
    }

    fn draw_audio_io_bar(&mut self, ui: &mut egui::Ui) {
        Frame::new()
            .fill(COLOR_PANEL)
            .corner_radius(CornerRadius::same(4))
            .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    let running = self.session.is_some();
                    let label = if running { "■ Stop Audio" } else { "▶ Start Audio" };
                    let color = if running { COLOR_RED } else { COLOR_GREEN };
                    if ui.button(RichText::new(label).strong().color(color)).clicked() {
                        if running {
                            self.stop_audio();
                        } else {
                            self.start_audio();
                        }
                    }

                    ui.separator();
                    ui.label(RichText::new("Routing:").size(11.0).color(COLOR_TEXT_MUTED));
                    let prev_mode = self.audio_mode;
                    ui.selectable_value(
                        &mut self.audio_mode,
                        StandaloneAudioMode::PinkNoiseCalibration,
                        "Pink Noise Cal",
                    );
                    ui.selectable_value(
                        &mut self.audio_mode,
                        StandaloneAudioMode::LivePassthrough,
                        "Live Passthrough",
                    );

                    device_picker(ui, "Out", &self.inventory.outputs, &mut self.output_device);
                    device_picker(ui, "Mic", &self.inventory.inputs, &mut self.mic_device);
                    if matches!(self.audio_mode, StandaloneAudioMode::LivePassthrough) {
                        device_picker(ui, "Ref", &self.inventory.inputs, &mut self.ref_device);
                    }

                    if ui.small_button("↻").on_hover_text("Rescan audio devices").clicked() {
                        self.inventory = AudioDeviceInventory::scan();
                    }

                    if prev_mode != self.audio_mode && self.session.is_some() {
                        self.start_audio();
                    }
                });
            });
    }

    fn handle_export(&mut self, snapshot: &UiSnapshot, cfg: &EngineConfig) {
        let Some(chain) = snapshot.best_chain.clone() else {
            return;
        };
        if let Some(path) = FileDialog::new()
            .add_filter("JSON Preset", &["json"])
            .set_file_name("audai-preset.json")
            .save_file()
        {
            let preset = PresetFile::new(
                snapshot.sample_rate.max(48000.0),
                *cfg,
                chain,
                snapshot.best_score,
            );
            match preset.to_json_pretty().map(|json| fs::write(&path, json)) {
                Ok(Ok(())) => {
                    self.ui_state.status_banner =
                        Some(format!("Exported preset to {}", path.display()));
                }
                Ok(Err(e)) => self.ui_state.status_banner = Some(format!("Write failed: {e}")),
                Err(e) => self.ui_state.status_banner = Some(format!("Serialize failed: {e}")),
            }
        }
    }

    fn handle_import(&mut self) {
        if let Some(path) = FileDialog::new().add_filter("JSON Preset", &["json"]).pick_file() {
            match fs::read_to_string(&path).map(|text| PresetFile::from_json(&text)) {
                Ok(Ok(preset)) => {
                    self.shared.set_config(preset.config);
                    self.learned_chain = Some(preset.chain.clone());
                    self.shared.send_command(EngineCommand::ApplyChain(preset.chain));
                    self.persist_now();
                    self.ui_state.status_banner =
                        Some(format!("Loaded preset from {}", path.display()));
                }
                Ok(Err(e)) => {
                    self.ui_state.status_banner = Some(format!("Invalid preset JSON: {e}"));
                }
                Err(e) => self.ui_state.status_banner = Some(format!("Read failed: {e}")),
            }
        }
    }
}

fn device_picker(
    ui: &mut egui::Ui,
    label: &str,
    devices: &[String],
    selected: &mut Option<String>,
) {
    let preview = selected.as_deref().unwrap_or("Default");
    ComboBox::from_id_salt(label)
        .selected_text(RichText::new(format!("{label}: {preview}")).size(11.0).color(COLOR_TEXT))
        .width(135.0)
        .show_ui(ui, |ui| {
            for dev in devices {
                ui.selectable_value(selected, Some(dev.clone()), dev);
            }
        });
}

impl eframe::App for AudaiStandaloneApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        ctx.request_repaint_after(Duration::from_millis(33));

        let cfg = self.shared.config();
        let snapshot = self.shared.snapshot();
        if let Some(best) = &snapshot.best_chain
            && self.learned_chain.as_ref().is_none_or(|prev| prev.id != best.id)
        {
            self.learned_chain = Some(best.clone());
            self.persist_now();
        }

        CentralPanel::default().show(ctx, |ui| {
            self.draw_audio_io_bar(ui);
            ui.add_space(4.0);

            let actions = draw_audai_ui(ui, &mut self.ui_state, &cfg, &snapshot);

            if let Some(next_cfg) = actions.updated_config {
                self.shared.set_config(next_cfg);
                self.persist_now();
            }
            if let Some(cmd) = actions.command {
                match cmd {
                    UiCommand::Reset => {
                        self.learned_chain = None;
                        self.shared.send_command(EngineCommand::Reset);
                        self.persist_now();
                    }
                    UiCommand::DetectDelay => {
                        self.shared.send_command(EngineCommand::DetectDelay);
                    }
                    UiCommand::ExportJson => {
                        self.handle_export(&snapshot, &cfg);
                    }
                    UiCommand::ImportJson => {
                        self.handle_import();
                    }
                }
            }
        });
    }

    fn on_exit(&mut self, _gl: Option<&GlowContext>) {
        self.session = None;
        self.persist_now();
    }
}

fn main() -> eframe::Result<()> {
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Audai — Autonomous Room Correction")
            .with_inner_size(Vec2::new(1000.0, 700.0))
            .with_min_inner_size(Vec2::new(820.0, 580.0)),
        ..NativeOptions::default()
    };

    eframe::run_native("Audai", options, Box::new(|cc| Ok(Box::new(AudaiStandaloneApp::new(cc)))))
}
