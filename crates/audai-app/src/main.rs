mod audio_io;

use audai_dsp::chain::StereoFilterChain;
use audai_engine::config::{EngineConfig, PresetFile};
use audai_engine::state::{EngineCommand, EngineShared, UiSnapshot};
use audai_ui::{
    AudaiUiState, COLOR_BORDER, COLOR_GREEN, COLOR_PANEL, COLOR_RED, COLOR_TEXT, COLOR_TEXT_MUTED,
    UiCommand, configure_theme, draw_audai_ui,
};
use audio_io::{
    ActiveAudioSession, AudioDeviceInventory, AudioRoutingConfig, ChannelPair, DeviceInfo,
    StandaloneAudioMode,
};
use eframe::glow::Context as GlowContext;
use eframe::{CreationContext, NativeOptions};
use egui::{
    CentralPanel, ComboBox, CornerRadius, Frame, Margin, RichText, Stroke, Ui, Vec2,
    ViewportBuilder,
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
    #[serde(default)]
    routing: AudioRoutingConfig,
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
    routing: AudioRoutingConfig,
    learned_chain: Option<StereoFilterChain>,
    session: Option<ActiveAudioSession>,
}

impl AudaiStandaloneApp {
    fn new(cc: &CreationContext<'_>) -> Self {
        configure_theme(&cc.egui_ctx);
        let persisted = load_app_state();
        let mut routing = persisted.routing;
        let inventory = AudioDeviceInventory::scan(routing.host_name.as_deref());
        routing.host_name = Some(inventory.active_host.clone());
        sync_default_devices(&inventory, &mut routing);

        let shared = EngineShared::new(persisted.config);

        Self {
            shared,
            ui_state: AudaiUiState::default(),
            inventory,
            routing,
            learned_chain: persisted.learned_chain,
            session: None,
        }
    }

    fn rescan_devices(&mut self) {
        self.inventory = AudioDeviceInventory::scan(self.routing.host_name.as_deref());
        self.routing.host_name = Some(self.inventory.active_host.clone());
        sync_default_devices(&self.inventory, &mut self.routing);
    }

    fn start_audio(&mut self) {
        self.session = None;
        match ActiveAudioSession::start(
            &self.routing,
            self.shared.clone(),
            self.learned_chain.clone(),
        ) {
            Ok(session) => {
                self.ui_state.status_banner = Some(format!(
                    "Audio running ({}) at {:.0} Hz",
                    session.host_label, session.sample_rate
                ));
                self.session = Some(session);
                self.persist_now();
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
            routing: self.routing.clone(),
            learned_chain: self.learned_chain.clone(),
        });
    }

    fn draw_audio_io_bar(&mut self, ui: &mut Ui) {
        let prev_routing = self.routing.clone();

        Frame::new()
            .fill(COLOR_PANEL)
            .corner_radius(CornerRadius::same(4))
            .stroke(Stroke::new(1.0_f32, COLOR_BORDER))
            .inner_margin(Margin::symmetric(10, 6))
            .show(ui, |ui| {
                self.draw_audio_primary_row(ui);
                ui.add_space(4.0);
                self.draw_audio_device_row(ui);
            });

        if self.routing.host_name != prev_routing.host_name {
            self.session = None;
            self.routing.output_device = None;
            self.routing.mic_device = None;
            self.routing.ref_device = None;
            self.rescan_devices();
            self.persist_now();
        } else if self.routing != prev_routing {
            self.persist_now();
            if self.session.is_some() {
                self.start_audio();
            }
        }
    }

    fn draw_audio_primary_row(&mut self, ui: &mut Ui) {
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
            host_picker(ui, &self.inventory.hosts, &mut self.routing.host_name);

            ui.separator();
            ui.label(RichText::new("Mode:").size(11.0).color(COLOR_TEXT_MUTED));
            ui.selectable_value(
                &mut self.routing.mode,
                StandaloneAudioMode::PinkNoiseCalibration,
                "Pink Noise Cal",
            );
            ui.selectable_value(
                &mut self.routing.mode,
                StandaloneAudioMode::LivePassthrough,
                "Live Passthrough",
            );
            ui.selectable_value(
                &mut self.routing.mode,
                StandaloneAudioMode::ExternalAmpTap,
                "External Amp (Dante Tap)",
            );

            if matches!(self.routing.mode, StandaloneAudioMode::ExternalAmpTap) {
                ui.checkbox(&mut self.routing.tap_send_pink_noise, "Emit Pink Noise")
                    .on_hover_text("Optionally send calibration pink noise out over Dante/output");
            }

            if ui.small_button("↻").on_hover_text("Rescan audio devices").clicked() {
                self.rescan_devices();
            }
        });
    }

    fn draw_audio_device_row(&mut self, ui: &mut Ui) {
        let needs_out = !matches!(self.routing.mode, StandaloneAudioMode::ExternalAmpTap)
            || self.routing.tap_send_pink_noise;
        let needs_ref = matches!(
            self.routing.mode,
            StandaloneAudioMode::LivePassthrough | StandaloneAudioMode::ExternalAmpTap
        );

        ui.horizontal_wrapped(|ui| {
            if needs_out {
                device_picker(ui, "Out", &self.inventory.outputs, &mut self.routing.output_device);
                let out_max = self.inventory.output_channels(self.routing.output_device.as_deref());
                channel_pair_picker(ui, "out_ch", out_max, &mut self.routing.out_channels);
                ui.separator();
            }

            if needs_ref {
                device_picker(ui, "Ref", &self.inventory.inputs, &mut self.routing.ref_device);
                let ref_max = self.inventory.input_channels(self.routing.ref_device.as_deref());
                channel_pair_picker(ui, "ref_ch", ref_max, &mut self.routing.ref_channels);
                ui.separator();
            }

            device_picker(ui, "Mic", &self.inventory.inputs, &mut self.routing.mic_device);
            let mic_max = self.inventory.input_channels(self.routing.mic_device.as_deref());
            channel_pair_picker(ui, "mic_ch", mic_max, &mut self.routing.mic_channels);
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

fn sync_default_devices(inventory: &AudioDeviceInventory, routing: &mut AudioRoutingConfig) {
    let valid_out = routing
        .output_device
        .as_deref()
        .is_some_and(|n| inventory.outputs.iter().any(|d| d.name == n));
    if !valid_out {
        routing.output_device = inventory.outputs.first().map(|d| d.name.clone());
    }

    let valid_mic =
        routing.mic_device.as_deref().is_some_and(|n| inventory.inputs.iter().any(|d| d.name == n));
    if !valid_mic {
        routing.mic_device = inventory.inputs.first().map(|d| d.name.clone());
    }

    let valid_ref =
        routing.ref_device.as_deref().is_some_and(|n| inventory.inputs.iter().any(|d| d.name == n));
    if !valid_ref {
        routing.ref_device = inventory.inputs.first().map(|d| d.name.clone());
    }
}

fn host_picker(ui: &mut Ui, hosts: &[String], selected: &mut Option<String>) {
    let preview = selected.as_deref().unwrap_or("Default");
    ComboBox::from_id_salt("audio-host")
        .selected_text(RichText::new(format!("API: {preview}")).size(11.0).color(COLOR_TEXT))
        .width(105.0)
        .show_ui(ui, |ui| {
            for h in hosts {
                ui.selectable_value(selected, Some(h.clone()), h);
            }
        });
}

fn device_picker(ui: &mut Ui, label: &str, devices: &[DeviceInfo], selected: &mut Option<String>) {
    let preview = selected.as_deref().unwrap_or("Default");
    ComboBox::from_id_salt(label)
        .selected_text(RichText::new(format!("{label}: {preview}")).size(11.0).color(COLOR_TEXT))
        .width(155.0)
        .show_ui(ui, |ui| {
            for dev in devices {
                let display = format!("{} ({} ch)", dev.name, dev.channels);
                ui.selectable_value(selected, Some(dev.name.clone()), display);
            }
        });
}

fn channel_pair_picker(ui: &mut Ui, id_prefix: &str, max_channels: u16, pair: &mut ChannelPair) {
    let limit = max_channels.max(1);
    pair.left = pair.left.min(limit - 1);
    pair.right = pair.right.min(limit - 1);

    ComboBox::from_id_salt(format!("{id_prefix}_l"))
        .selected_text(RichText::new(format!("L:{}", pair.left + 1)).size(10.5).color(COLOR_TEXT))
        .width(46.0)
        .show_ui(ui, |ui| {
            for ch in 0..limit {
                ui.selectable_value(&mut pair.left, ch, format!("Ch {}", ch + 1));
            }
        });

    ComboBox::from_id_salt(format!("{id_prefix}_r"))
        .selected_text(RichText::new(format!("R:{}", pair.right + 1)).size(10.5).color(COLOR_TEXT))
        .width(46.0)
        .show_ui(ui, |ui| {
            for ch in 0..limit {
                ui.selectable_value(&mut pair.right, ch, format!("Ch {}", ch + 1));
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
            .with_inner_size(Vec2::new(1060.0, 720.0))
            .with_min_inner_size(Vec2::new(860.0, 600.0)),
        ..NativeOptions::default()
    };

    eframe::run_native("Audai", options, Box::new(|cc| Ok(Box::new(AudaiStandaloneApp::new(cc)))))
}
