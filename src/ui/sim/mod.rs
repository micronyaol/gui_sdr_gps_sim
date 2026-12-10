//! SDR GPS simulator page and its four tabs.

use eframe::egui;
use std::sync::atomic::Ordering;

use crate::app::{MyApp, SimTab};
use crate::gps_sim::Constellation;
use crate::ui::sim::dynamic::show_sim_dynamic_tab;
use crate::ui::sim::fixed::show_sim_static_tab;
use crate::ui::sim::interactive::show_sim_interactive_tab;
use crate::ui::sim::settings::show_sim_settings_tab;

pub(crate) mod dynamic;
pub(crate) mod fixed;
pub(crate) mod interactive;
pub(crate) mod settings;

/// Fixed header for the GPS simulator page: title plus Start/Stop buttons.
///
/// Rendered in a top panel outside the page scroll area so it stays visible.
pub(crate) fn show_sdr_gps_header(app: &mut MyApp, ui: &mut egui::Ui) {
    if app.sim_tab != SimTab::Settings {
        app.sim_last_mode = app.sim_tab;
    }
    let mode = app.sim_last_mode;
    let mode_name = match mode {
        SimTab::Static => "Static",
        SimTab::Interactive => "Interactive",
        SimTab::Settings | SimTab::Dynamic => "Dynamic",
    };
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
                .add_enabled(ready, egui::Button::new(format!("▶  Start {mode_name}")))
                .on_hover_text(format!("Start the {mode_name} simulation mode."))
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
    ui.add_space(2.0);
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
}

/// Renders the satellite status line, per-constellation counts and PRN table.
///
/// Each row is `(prn, constellation, azimuth°, elevation°)`.
pub(crate) fn show_sat_status(ui: &mut egui::Ui, table_id: &str, sats: &[SatRow]) {
    let gps = sats.iter().filter(|s| s.1 == Constellation::Gps).count();
    let gal = sats.len() - gps;
    ui.label(format!(
        "Satellites in view: {} (GPS {gps}, Galileo {gal})",
        sats.len()
    ));
    egui::Grid::new(table_id)
        .striped(true)
        .min_col_width(60.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new("Type").strong());
            ui.label(egui::RichText::new("PRN").strong());
            ui.label(egui::RichText::new("Azimuth").strong());
            ui.label(egui::RichText::new("Elevation").strong());
            ui.end_row();
            for &(prn, constellation, az_deg, el_deg) in sats {
                let (name, prefix) = match constellation {
                    Constellation::Gps => ("GPS", 'G'),
                    Constellation::Galileo => ("Galileo", 'E'),
                };
                ui.label(name);
                ui.label(format!("{prefix}{prn:02}"));
                ui.label(format!("{az_deg:.1}°"));
                ui.label(format!("{el_deg:.1}°"));
                ui.end_row();
            }
        });
}

/// Satellite row for [`show_sat_status`]: `(prn, constellation, azimuth°, elevation°)`.
pub(crate) type SatRow = (u8, Constellation, f64, f64);

pub(crate) fn show_sdr_gps_page(app: &mut MyApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add_space(4.0);

    match app.sim_tab {
        SimTab::Dynamic => show_sim_dynamic_tab(app, ui),
        SimTab::Static => show_sim_static_tab(app, ui),
        SimTab::Interactive => show_sim_interactive_tab(app, ui, ctx),
        SimTab::Settings => show_sim_settings_tab(app, ui),
    }
}
