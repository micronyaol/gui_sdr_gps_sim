//! SDR GPS simulator page and its four tabs.

use eframe::egui;
use std::sync::atomic::Ordering;

use crate::app::{MyApp, SimTab};
use crate::ui::sim::dynamic::show_sim_dynamic_tab;
use crate::ui::sim::fixed::show_sim_static_tab;
use crate::ui::sim::interactive::show_sim_interactive_tab;
use crate::ui::sim::settings::show_sim_settings_tab;

pub(crate) mod dynamic;
pub(crate) mod fixed;
pub(crate) mod interactive;
pub(crate) mod settings;

pub(crate) fn show_sdr_gps_page(app: &mut MyApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    if app.sim_tab != SimTab::Settings {
        app.sim_last_mode = app.sim_tab;
    }
    let mode = app.sim_last_mode;
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.heading("GPS L1 C/A Simulator");
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let running = app.sim_thread.is_some()
                || app.sim_static_thread.is_some()
                || app.sim_interactive_thread.is_some();
            if ui
                .add_enabled(running, egui::Button::new("■  Stop"))
                .on_hover_text("Stop all running simulations.")
                .clicked()
            {
                app.sim_stop_flag.store(true, Ordering::Relaxed);
                app.sim_static_stop_flag.store(true, Ordering::Relaxed);
                app.sim_interactive_stop_flag.store(true, Ordering::Relaxed);
            }

            let rinex_ready = app.sim_rinex_path.is_some() && app.sim_rinex_analysis.is_none();
            let coords_ready = |lat: &str, lon: &str| {
                lat.trim().parse::<f64>().is_ok() && lon.trim().parse::<f64>().is_ok()
            };
            let ready = rinex_ready
                && match mode {
                    SimTab::Dynamic => app.sim_motion_path.is_some() && app.sim_thread.is_none(),
                    SimTab::Static => {
                        app.sim_static_thread.is_none()
                            && coords_ready(&app.sim_static_lat, &app.sim_static_lon)
                    }
                    SimTab::Interactive => {
                        app.sim_interactive_thread.is_none()
                            && coords_ready(&app.sim_interactive_lat, &app.sim_interactive_lon)
                    }
                    SimTab::Settings => false,
                };
            if ui
                .add_enabled(ready, egui::Button::new("▶  Start"))
                .on_hover_text("Start the selected simulation mode, including from Settings.")
                .clicked()
            {
                match mode {
                    SimTab::Dynamic => app.start_simulation(),
                    SimTab::Static => app.start_static_simulation(),
                    SimTab::Interactive => app.start_interactive_simulation(),
                    SimTab::Settings => {}
                }
            }
        });
    });
    ui.separator();
    ui.add_space(6.0);

    ui.add_space(4.0);
    ui.horizontal(|ui| {
        ui.selectable_value(&mut app.sim_tab, SimTab::Dynamic, "Dynamic Mode")
            .on_hover_text(
                "Simulate a moving receiver following a pre-recorded UMF motion CSV route.",
            );
        ui.selectable_value(&mut app.sim_tab, SimTab::Static, "Static Mode")
            .on_hover_text(
                "Simulate a stationary receiver at a fixed WGS-84 position, looping indefinitely.",
            );
        ui.selectable_value(&mut app.sim_tab, SimTab::Interactive, "Interactive Mode")
            .on_hover_text(
                "Steer the simulated receiver in real time using keyboard controls \
                 (W/S/A/D/E/Q) — no motion file required.",
            );
        ui.selectable_value(&mut app.sim_tab, SimTab::Settings, "Settings")
            .on_hover_text(
                "Configure simulation parameters and HackRF hardware settings \
                 shared by both Dynamic and Static modes.",
            );
    });
    ui.separator();

    match app.sim_tab {
        SimTab::Dynamic => show_sim_dynamic_tab(app, ui),
        SimTab::Static => show_sim_static_tab(app, ui),
        SimTab::Interactive => show_sim_interactive_tab(app, ui, ctx),
        SimTab::Settings => show_sim_settings_tab(app, ui),
    }
}
