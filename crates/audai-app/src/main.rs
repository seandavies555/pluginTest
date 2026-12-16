mod audio_io;

use audai_aes67::discovery::SapDiscovery;
use audai_aes67::net::{NetworkInterface, list_ipv4_interfaces};
use audai_aes67::ptp::{PtpClockRef, PtpMonitor};
use audai_aes67::rtp::AudioEncoding;
use audai_aes67::sap::Aes67StreamDescriptor;
use audai_dsp::chain::StereoFilterChain;
use audai_engine::config::{EngineConfig, PresetFile};
use audai_engine::state::{EngineCommand, EngineShared, UiSnapshot};
use audai_ui::{
    AudaiUiState, COLOR_BLUE, COLOR_BORDER, COLOR_GREEN, COLOR_PANEL, COLOR_RED, COLOR_TEXT,
    COLOR_TEXT_MUTED, UiCommand, configure_theme, draw_audai_ui,
};
use audio_io::{
    ActiveAudioSession, AudioDeviceInventory, AudioRoutingConfig, ChannelPair, DeviceInfo,
    StandaloneAudioMode,
};
use eframe::glow::Context as GlowContext;
use eframe::{CreationContext, NativeOptions};
use egui::{
    CentralPanel, ComboBox, CornerRadius, DragValue, Frame, Margin, RichText, Stroke, TextEdit, Ui,
    Vec2, ViewportBuilder,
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
    nic_list: Vec<NetworkInterface>,
    routing: AudioRoutingConfig,
    sap_discovery: Option<SapDiscovery>,
    ptp_monitor: Option<PtpMonitor>,
    learned_chain: Option<StereoFilterChain>,
    session: Option<ActiveAudioSession>,
}

impl AudaiStandaloneApp {
    fn new(cc: &CreationContext<'_>) -> Self {
        configure_theme(&cc.egui_ctx);
        let persisted = load_app_state();
        let mut routing = persisted.routing;
        let inventory = AudioDeviceInventory::scan(routing.host_name.as_deref());
        let nic_list = list_ipv4_interfaces();
        routing.host_name = Some(inventory.active_host.clone());
        sync_default_devices(&inventory, &mut routing);

        let (sap_discovery, ptp_monitor) = if routing.is_aes67() {
            let iface = routing.aes67.parsed_interface_ip();
            (Some(SapDiscovery::start(iface)), Some(PtpMonitor::start(iface)))
        } else {
            (None, None)
        };

        let shared = EngineShared::new(persisted.config);

        Self {
            shared,
            ui_state: AudaiUiState::default(),
            inventory,
            nic_list,
            routing,
            sap_discovery,
            ptp_monitor,
            learned_chain: persisted.learned_chain,
            session: None,
        }
    }

    fn current_ptp_clock(&self) -> Option<PtpClockRef> {
        self.ptp_monitor
            .as_ref()
            .and_then(PtpMonitor::grandmaster)
            .or_else(|| self.sap_discovery.as_ref().and_then(SapDiscovery::observed_ptp_clock))
    }

    fn restart_aes67_monitors(&mut self) {
        if self.routing.is_aes67() {
            let iface = self.routing.aes67.parsed_interface_ip();
            self.sap_discovery = Some(SapDiscovery::start(iface));
            self.ptp_monitor = Some(PtpMonitor::start(iface));
        } else {
            self.sap_discovery = None;
            self.ptp_monitor = None;
        }
    }

    fn rescan_devices(&mut self) {
        self.inventory = AudioDeviceInventory::scan(self.routing.host_name.as_deref());
        self.nic_list = list_ipv4_interfaces();
        self.routing.host_name = Some(self.inventory.active_host.clone());
        sync_default_devices(&self.inventory, &mut self.routing);
        self.restart_aes67_monitors();
    }

    fn start_audio(&mut self) {
        self.session = None;
        match ActiveAudioSession::start(
            &self.routing,
            self.shared.clone(),
            self.learned_chain.clone(),
            self.current_ptp_clock(),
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
                if self.routing.is_aes67() {
                    self.draw_aes67_row(ui);
                } else {
                    self.draw_audio_device_row(ui);
                }
            });

        if self.routing.host_name != prev_routing.host_name {
            self.session = None;
            self.routing.output_device = None;
            self.routing.mic_device = None;
            self.routing.ref_device = None;
            self.rescan_devices();
            self.persist_now();
        } else if self.routing != prev_routing {
            if self.routing.aes67.interface_ip != prev_routing.aes67.interface_ip {
                self.restart_aes67_monitors();
            }
            self.persist_now();
            if !self.routing.is_aes67() && self.session.is_some() {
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
                StandaloneAudioMode::OnDeviceEq,
                "On-Device EQ",
            );
            ui.selectable_value(
                &mut self.routing.mode,
                StandaloneAudioMode::PinkNoiseCalibration,
                "Pink Noise Cal",
            );

            if ui.small_button("↻").on_hover_text("Rescan audio devices / SAP").clicked() {
                self.rescan_devices();
            }

            if let Some(telemetry) =
                self.session.as_ref().and_then(ActiveAudioSession::telemetry_label)
            {
                ui.separator();
                ui.label(RichText::new(telemetry).size(10.5).color(COLOR_BLUE));
            }
        });
    }

    fn draw_audio_device_row(&mut self, ui: &mut Ui) {
        let needs_ref = matches!(self.routing.mode, StandaloneAudioMode::OnDeviceEq);

        ui.horizontal_wrapped(|ui| {
            device_picker(ui, "Out", &self.inventory.outputs, &mut self.routing.output_device);
            let out_max = self.inventory.output_channels(self.routing.output_device.as_deref());
            channel_pair_picker(ui, "out_ch", out_max, &mut self.routing.out_channels);
            ui.separator();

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

    fn draw_aes67_row(&mut self, ui: &mut Ui) {
        let discovered = self.sap_discovery.as_ref().map_or_else(Vec::new, SapDiscovery::streams);
        let sap_err = self.sap_discovery.as_ref().and_then(SapDiscovery::last_error);

        ui.horizontal_wrapped(|ui| {
            ui.label(RichText::new("TX:").size(11.0).color(COLOR_TEXT_MUTED));
            ui.add(
                TextEdit::singleline(&mut self.routing.aes67.tx_addr)
                    .desired_width(92.0)
                    .hint_text("239.69.42.1"),
            );
            ui.add(DragValue::new(&mut self.routing.aes67.tx_port).range(1024..=65535));

            ui.separator();
            ui.label(RichText::new("Mic RX:").size(11.0).color(COLOR_TEXT_MUTED));
            sap_stream_picker(
                ui,
                "aes67-mic-sap",
                &discovered,
                &mut self.routing.aes67.mic_addr,
                &mut self.routing.aes67.mic_port,
                &mut self.routing.aes67.mic_total_channels,
                &mut self.routing.aes67.mic_encoding,
            );
            ui.add(
                TextEdit::singleline(&mut self.routing.aes67.mic_addr)
                    .desired_width(92.0)
                    .hint_text("239.69.x.x"),
            );
            ui.add(DragValue::new(&mut self.routing.aes67.mic_port).range(1024..=65535));
            channel_pair_picker(
                ui,
                "aes67_mic_ch",
                self.routing.aes67.mic_total_channels,
                &mut self.routing.mic_channels,
            );

            if matches!(self.routing.mode, StandaloneAudioMode::OnDeviceEq) {
                ui.separator();
                ui.label(RichText::new("Ref RX:").size(11.0).color(COLOR_TEXT_MUTED));
                sap_stream_picker(
                    ui,
                    "aes67-ref-sap",
                    &discovered,
                    &mut self.routing.aes67.ref_addr,
                    &mut self.routing.aes67.ref_port,
                    &mut self.routing.aes67.ref_total_channels,
                    &mut self.routing.aes67.ref_encoding,
                );
                ui.add(
                    TextEdit::singleline(&mut self.routing.aes67.ref_addr)
                        .desired_width(92.0)
                        .hint_text("239.69.x.x"),
                );
                ui.add(DragValue::new(&mut self.routing.aes67.ref_port).range(1024..=65535));
                channel_pair_picker(
                    ui,
                    "aes67_ref_ch",
                    self.routing.aes67.ref_total_channels,
                    &mut self.routing.ref_channels,
                );
            }

            ui.separator();
            nic_picker(ui, &self.nic_list, &mut self.routing.aes67.interface_ip);

            if let Some(ptp) = self.current_ptp_clock() {
                ui.label(
                    RichText::new(format!("PTP GM {} (d{})", ptp.format_eui64(), ptp.domain))
                        .size(10.0)
                        .color(COLOR_GREEN),
                );
            } else {
                ui.label(RichText::new("PTP: none").size(10.0).color(COLOR_TEXT_MUTED))
                    .on_hover_text("Listening on PTPv2 224.0.1.129:320 and SAP SDP for Dante GM");
            }

            if let Some(err) = sap_err {
                ui.label(RichText::new(err).size(10.5).color(COLOR_RED));
            }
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

fn nic_picker(ui: &mut Ui, nics: &[NetworkInterface], selected_ip: &mut String) {
    let preview = if selected_ip.trim().is_empty() {
        "Auto".to_owned()
    } else {
        nics.iter()
            .find(|n| n.ip.to_string() == selected_ip.trim())
            .map_or_else(|| selected_ip.clone(), NetworkInterface::display_label)
    };
    ComboBox::from_id_salt("aes67-nic")
        .selected_text(RichText::new(format!("NIC: {preview}")).size(10.5).color(COLOR_TEXT))
        .width(150.0)
        .show_ui(ui, |ui| {
            if ui.selectable_label(selected_ip.trim().is_empty(), "Auto (0.0.0.0)").clicked() {
                selected_ip.clear();
            }
            for nic in nics {
                let ip_str = nic.ip.to_string();
                let is_sel = selected_ip.trim() == ip_str;
                if ui.selectable_label(is_sel, nic.display_label()).clicked() {
                    *selected_ip = ip_str;
                }
            }
        });
}

fn sap_stream_picker(
    ui: &mut Ui,
    id: &str,
    streams: &[Aes67StreamDescriptor],
    addr: &mut String,
    port: &mut u16,
    total_ch: &mut u16,
    encoding: &mut AudioEncoding,
) {
    let label =
        if streams.is_empty() { "SAP (0)".to_owned() } else { format!("SAP ({})", streams.len()) };
    ComboBox::from_id_salt(id)
        .selected_text(RichText::new(label).size(10.5).color(COLOR_TEXT))
        .width(68.0)
        .show_ui(ui, |ui| {
            if streams.is_empty() {
                ui.label(RichText::new("No SAP streams seen yet").color(COLOR_TEXT_MUTED));
            }
            for s in streams {
                let text = format!(
                    "{} ({}:{}, {} {}ch)",
                    s.name,
                    s.multicast_addr,
                    s.port,
                    s.encoding.sdp_name(),
                    s.channels
                );
                if ui.selectable_label(false, text).clicked() {
                    *addr = s.multicast_addr.to_string();
                    *port = s.port;
                    *total_ch = s.channels.max(1);
                    *encoding = s.encoding;
                }
            }
        });
}

fn sync_default_devices(inventory: &AudioDeviceInventory, routing: &mut AudioRoutingConfig) {
    if routing.is_aes67() {
        return;
    }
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
        .width(120.0)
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

        if let Some(session) = &self.session {
            session.set_ptp_refclk(self.current_ptp_clock());
        }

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
        self.sap_discovery = None;
        self.ptp_monitor = None;
        self.persist_now();
    }
}

fn main() -> eframe::Result<()> {
    let options = NativeOptions {
        viewport: ViewportBuilder::default()
            .with_title("Audai — Autonomous Room Correction")
            .with_inner_size(Vec2::new(1080.0, 720.0))
            .with_min_inner_size(Vec2::new(880.0, 600.0)),
        ..NativeOptions::default()
    };

    eframe::run_native("Audai", options, Box::new(|cc| Ok(Box::new(AudaiStandaloneApp::new(cc)))))
}
