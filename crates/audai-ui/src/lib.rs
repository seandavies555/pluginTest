use audai_engine::config::EngineConfig;
use audai_engine::state::UiSnapshot;
use egui::{Color32, Context, Stroke, Visuals};

pub mod filters;
pub mod history;
pub mod settings;
pub mod spectrum;
pub mod top_bar;

pub const COLOR_BG: Color32 = Color32::from_rgb(20, 21, 24);
pub const COLOR_PANEL: Color32 = Color32::from_rgb(28, 30, 35);
pub const COLOR_PLOT_BG: Color32 = Color32::from_rgb(24, 26, 32);
pub const COLOR_BORDER: Color32 = Color32::from_rgb(48, 54, 61);
pub const COLOR_GRID: Color32 = Color32::from_rgb(37, 41, 50);
pub const COLOR_TEXT_MUTED: Color32 = Color32::from_rgb(139, 148, 158);
pub const COLOR_TEXT: Color32 = Color32::from_rgb(230, 232, 236);
pub const COLOR_GREEN: Color32 = Color32::from_rgb(34, 211, 138);
pub const COLOR_RED: Color32 = Color32::from_rgb(248, 81, 73);
pub const COLOR_BLUE: Color32 = Color32::from_rgb(56, 189, 248);
pub const COLOR_AMBER: Color32 = Color32::from_rgb(245, 158, 11);
pub const COLOR_PURPLE: Color32 = Color32::from_rgb(167, 139, 250);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum FilterChannelTab {
    #[default]
    Left,
    Right,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TraceKind {
    Current,
    Best,
    Diff,
    Target,
}

impl TraceKind {
    const fn bit(self) -> u8 {
        match self {
            Self::Current => 1 << 0,
            Self::Best => 1 << 1,
            Self::Diff => 1 << 2,
            Self::Target => 1 << 3,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TraceVisibility {
    mask: u8,
}

impl TraceVisibility {
    pub const fn is_visible(self, kind: TraceKind) -> bool {
        (self.mask & kind.bit()) != 0
    }

    pub const fn toggle(&mut self, kind: TraceKind) {
        self.mask ^= kind.bit();
    }
}

impl Default for TraceVisibility {
    fn default() -> Self {
        Self { mask: 0b1111 }
    }
}

#[derive(Debug, Clone, Default)]
pub struct AudaiUiState {
    pub traces: TraceVisibility,
    pub show_settings: bool,
    pub show_history: bool,
    pub filter_tab: FilterChannelTab,
    pub status_banner: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiCommand {
    Reset,
    DetectDelay,
    ExportJson,
    ImportJson,
}

#[derive(Debug, Clone, Copy, Default)]
pub struct UiActions {
    pub updated_config: Option<EngineConfig>,
    pub command: Option<UiCommand>,
}

pub fn configure_theme(ctx: &Context) {
    let mut visuals = Visuals::dark();
    visuals.window_fill = COLOR_BG;
    visuals.panel_fill = COLOR_BG;
    visuals.extreme_bg_color = COLOR_PLOT_BG;
    visuals.widgets.noninteractive.bg_fill = COLOR_PANEL;
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(35, 39, 48);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(44, 49, 60);
    visuals.widgets.active.bg_fill = Color32::from_rgb(56, 63, 76);
    visuals.selection.bg_fill = Color32::from_rgb(29, 78, 216);
    ctx.set_visuals(visuals);
}

pub fn draw_audai_ui(
    ui: &mut egui::Ui,
    ui_state: &mut AudaiUiState,
    config: &EngineConfig,
    snapshot: &UiSnapshot,
) -> UiActions {
    let mut next_config = *config;
    let mut actions = UiActions::default();

    top_bar::draw(ui, ui_state, &mut next_config, snapshot, &mut actions);
    ui.add_space(4.0);
    filters::draw(ui, ui_state, config, snapshot);

    if let Some(banner) = ui_state.status_banner.as_deref() {
        let mut clear_banner = false;
        ui.add_space(3.0);
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new(banner).size(11.0).color(COLOR_BLUE));
            if ui.small_button("×").clicked() {
                clear_banner = true;
            }
        });
        if clear_banner {
            ui_state.status_banner = None;
        }
    }

    ui.add_space(5.0);

    if ui_state.show_settings {
        egui::SidePanel::right("audai-settings-panel")
            .resizable(false)
            .exact_width(270.0)
            .frame(
                egui::Frame::new()
                    .fill(COLOR_PANEL)
                    .inner_margin(10.0)
                    .stroke(Stroke::new(1.0_f32, COLOR_BORDER)),
            )
            .show_inside(ui, |ui| {
                settings::draw(ui, &mut next_config, snapshot, &mut actions);
            });
    }

    if ui_state.show_history {
        egui::TopBottomPanel::bottom("audai-history-panel")
            .resizable(false)
            .exact_height(110.0)
            .frame(
                egui::Frame::new()
                    .fill(COLOR_PANEL)
                    .inner_margin(8.0)
                    .stroke(Stroke::new(1.0_f32, COLOR_BORDER)),
            )
            .show_inside(ui, |ui| {
                history::draw(ui, snapshot);
            });
    }

    egui::CentralPanel::default()
        .frame(egui::Frame::new().fill(COLOR_BG).inner_margin(4.0))
        .show_inside(ui, |ui| {
            spectrum::draw(ui, ui_state, config, snapshot);
        });

    if next_config != *config {
        actions.updated_config = Some(next_config);
    }

    actions
}
