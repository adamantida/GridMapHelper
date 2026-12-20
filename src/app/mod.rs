//! Состояние приложения и точка запуска eframe.

use eframe::egui;

pub mod actions;
pub mod history;
pub mod state;
pub mod tab;
pub mod tabs;

pub use actions::*;
pub use history::*;
pub use state::*;
pub use tab::*;
pub use tabs::*;

/// Минимальное приложение-каркас: тёмное окно 1440×900 с заглушкой.
pub struct GridMapApp;

impl GridMapApp {
    fn new(cc: &eframe::CreationContext<'_>) -> Self {
        cc.egui_ctx.set_theme(egui::Theme::Dark);
        Self
    }
}

impl eframe::App for GridMapApp {
    // В eframe 0.38 обязательный метод отрисовки называется `ui` (не `update`).
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading("GridMapHelper");
            ui.label("Каркас приложения «Атлас Мастера».");
        });
    }

    fn clear_color(&self, visuals: &egui::Visuals) -> [f32; 4] {
        visuals.panel_fill.to_normalized_gamma_f32()
    }
}

/// Запускает нативное окно приложения.
pub fn run() -> eframe::Result {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("GridMapHelper")
            .with_inner_size([1440.0, 900.0])
            .with_min_inner_size([1100.0, 700.0]),
        ..Default::default()
    };

    eframe::run_native(
        "GridMapHelper",
        options,
        Box::new(|cc| Ok(Box::new(GridMapApp::new(cc)))),
    )
}

#[cfg(test)]
mod tests;
