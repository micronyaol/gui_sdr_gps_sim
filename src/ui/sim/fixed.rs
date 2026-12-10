//! Static Mode tab - transmits from one fixed position, looping indefinitely.

use crate::ui::language::{tr, tr_format};
use eframe::egui;
use egui_extras::Column;
use walkers::{Map, lat_lon};

use crate::app::MyApp;
use crate::map_plugin::{ClickCapturePlugin, WaypointMarkerPlugin};
use crate::ui::widgets::{
    add_map_zoom_controls, group_full_width, map_position, map_split, section_title,
};

pub(crate) fn show_sim_static_tab(app: &mut MyApp, ui: &mut egui::Ui) {
    if !app.waypoints_loaded {
        app.load_waypoints();
    }
    map_split(
        ui,
        "sim_static_split",
        app,
        show_static_map,
        show_static_controls,
    );
}

fn show_static_map(app: &mut MyApp, ui: &mut egui::Ui) {
    if app.sim_static_map_tiles.is_none() {
        app.sim_static_map_tiles = Some(crate::ui::widgets::new_map_tiles(ui.ctx()));
    }
    let marker: Vec<_> = map_position(&app.sim_static_lat, &app.sim_static_lon)
        .map(|pos| vec![(pos, egui::Color32::from_rgb(70, 150, 255))])
        .unwrap_or_default();
    let pos = lat_lon(
        app.sim_static_lat
            .trim()
            .parse()
            .unwrap_or(52.373_086_876_219_91),
        app.sim_static_lon
            .trim()
            .parse()
            .unwrap_or(4.893_432_625_781_817),
    );
    let map = Map::new(
        app.sim_static_map_tiles
            .as_mut()
            .map(|t| t as &mut dyn walkers::Tiles),
        &mut app.sim_static_map_memory,
        pos,
    )
    .zoom_gesture(true)
    .zoom_with_ctrl(false)
    .panning(false)
    .with_plugin(ClickCapturePlugin {
        out: &mut app.sim_static_map_clicked,
    })
    .with_plugin(WaypointMarkerPlugin { markers: &marker });
    let response = ui.add_sized(ui.available_size(), map);
    add_map_zoom_controls(
        ui,
        response.rect,
        "sim_static_map_zoom",
        &mut app.sim_static_map_memory,
    );
    if let Some(click) = app.sim_static_map_clicked.take() {
        app.sim_static_lat = format!("{:.6}", click.position.y());
        app.sim_static_lon = format!("{:.6}", click.position.x());
        app.sim_static_wp_selected_row = None;
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "static tab: RINEX file group, waypoint picker, map, position group, control buttons, and status panel"
)]
fn show_static_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    ui.add_space(4.0);

    // ── Waypoint picker ───────────────────────────────────────────────────────
    // Lazily load waypoints (safe to call repeatedly; guard is inside load_waypoints).
    if !app.waypoints_loaded {
        app.load_waypoints();
    }

    // Snapshot to avoid borrow conflicts inside egui closures.
    let waypoints_snap: Vec<crate::waypoint::Waypoint> = app.waypoints.clone();
    let current_selected = app.sim_static_wp_selected_row;
    let mut new_selected: Option<usize> = None;

    group_full_width(ui, |ui| {
        section_title(ui, ("Select from Waypoints", "Выбор путевой точки"));

        egui::ScrollArea::vertical()
            .id_salt("sim_static_wp_scroll")
            .max_height(180.0)
            .show(ui, |ui| {
                egui_extras::TableBuilder::new(ui)
                    .column(Column::initial(160.0).at_least(80.0)) // Name
                    .column(Column::initial(160.0).at_least(80.0)) // Location
                    .column(Column::initial(130.0).at_least(80.0)) // Category
                    .sense(egui::Sense::click())
                    .resizable(true)
                    .striped(true)
                    .header(24.0, |mut row| {
                        row.col(|ui| {
                            ui.strong(tr(ui, "Name", "Название"));
                        });
                        row.col(|ui| {
                            ui.strong(tr(ui, "Location", "Место"));
                        });
                        row.col(|ui| {
                            ui.strong(tr(ui, "Category", "Категория"));
                        });
                    })
                    .body(|mut body| {
                        for (idx, wp) in waypoints_snap.iter().enumerate() {
                            body.row(22.0, |mut row| {
                                row.set_selected(current_selected == Some(idx));
                                row.col(|ui| {
                                    ui.label(&wp.name);
                                });
                                row.col(|ui| {
                                    ui.label(&wp.location);
                                });
                                row.col(|ui| {
                                    ui.label(&wp.category);
                                });
                                if row.response().clicked() {
                                    new_selected = Some(idx);
                                }
                            });
                        }
                    });
            });
    });

    // Apply row selection: fill position fields and centre the map.
    if let Some(idx) = new_selected {
        if let Some(wp) = waypoints_snap.get(idx) {
            app.sim_static_wp_selected_row = Some(idx);
            app.sim_static_lat = format!("{:.6}", wp.lat);
            app.sim_static_lon = format!("{:.6}", wp.lon);
            app.sim_static_map_memory.center_at(lat_lon(wp.lat, wp.lon));
        }
    }

    ui.add_space(4.0);

    ui.add_space(8.0);

    // ── Static position ───────────────────────────────────────────────────────
    let running = app.sim_static_thread.is_some();
    ui.add_enabled_ui(!running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("Static Position", "Неподвижная точка"));

            ui.horizontal(|ui| {
                ui.label(tr(ui, "Latitude (°): ", "Широта (°): "));
                ui.text_edit_singleline(&mut app.sim_static_lat)
                    .on_hover_text(tr(
                        ui,
                        "WGS-84 latitude in decimal degrees, e.g. 52.3702",
                        "Широта WGS-84 в десятичных градусах, например 52.3702.",
                    ));
            });
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Longitude (°):", "Долгота (°):"));
                ui.text_edit_singleline(&mut app.sim_static_lon)
                    .on_hover_text(tr(
                        ui,
                        "WGS-84 longitude in decimal degrees, e.g. 4.8952",
                        "Долгота WGS-84 в десятичных градусах, например 4.8952.",
                    ));
            });
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Altitude (m): ", "Высота (м): "));
                ui.text_edit_singleline(&mut app.sim_static_alt)
                    .on_hover_text(tr(
                        ui,
                        "Height above WGS-84 ellipsoid in metres",
                        "Высота над эллипсоидом WGS-84 в метрах.",
                    ));
            });
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Loop duration:", "Длительность цикла:"));
                ui.add(
                    egui::DragValue::new(&mut app.sim_static_loop_duration)
                        .range(30.0..=3600.0)
                        .speed(10.0)
                        .suffix(tr(ui, " s", " с")),
                )
                .on_hover_text(tr(
                    ui,
                    "Duration of each simulation pass before the loop restarts.\n\
                     GPS receivers need ≥ 30 s to acquire a signal.\n\
                     Recommended: ≥ 300 s.",
                    "Длительность прохода до перезапуска цикла.\n\
                     Приёмникам GPS нужно не менее 30 с для захвата сигнала.\n\
                     Рекомендуется не менее 300 с.",
                ));
            });
        });
    });

    ui.add_space(8.0);

    // ── Control buttons ───────────────────────────────────────────────────────
    let lat_ok =
        !app.sim_static_lat.trim().is_empty() && app.sim_static_lat.trim().parse::<f64>().is_ok();
    let lon_ok =
        !app.sim_static_lon.trim().is_empty() && app.sim_static_lon.trim().parse::<f64>().is_ok();
    if !lat_ok || !lon_ok {
        ui.label(
            egui::RichText::new(tr(
                ui,
                "Enter a valid latitude and longitude to enable start.",
                "Для запуска введите допустимые широту и долготу.",
            ))
            .small()
            .color(egui::Color32::YELLOW),
        );
    }

    ui.add_space(8.0);

    // ── Status panel ──────────────────────────────────────────────────────────
    group_full_width(ui, |ui| {
        section_title(ui, ("Status", "Состояние"));

        let state = match app.sim_static_state.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => crate::simulator::SimState::default(),
        };

        super::show_status(ui, &state, crate::app::SimTab::Static, false);

        let progress = if state.total_steps > 0 {
            state.current_step as f32 / state.total_steps as f32
        } else {
            0.0
        };
        ui.add(
            egui::ProgressBar::new(progress)
                .text(tr_format!(
                    ui,
                    "{:.0}%  ({:.0} s / {:.0} s)",
                    "{:.0}%  ({:.0} с / {:.0} с)",
                    progress * 100.0,
                    state.current_step as f64 / 10.0,
                    state.total_steps as f64 / 10.0,
                ))
                .desired_width(500.0),
        )
        .on_hover_text(tr(
            ui,
            "Progress through the current loop pass: elapsed / loop duration.",
            "Ход текущего прохода: прошедшее время / длительность цикла.",
        ));

        ui.label(tr_format!(
            ui,
            "Bytes transmitted: {:.2} MB",
            "Передано данных: {:.2} МБ",
            state.bytes_sent as f64 / 1_000_000.0
        ))
        .on_hover_text(tr(
            ui,
            "Total IQ data sent to the HackRF USB bulk endpoint.",
            "Объём данных IQ, переданных через USB в HackRF.",
        ));

        if state.status == crate::simulator::SimStatus::Running
            || state.status == crate::simulator::SimStatus::Done
        {
            if state.lat_deg != 0.0 || state.lon_deg != 0.0 {
                super::show_position(ui, &state);
            }

            if !state.satellites.is_empty() {
                ui.add_space(4.0);
                let sats: Vec<crate::ui::sim::SatRow> = state
                    .satellites
                    .iter()
                    .map(|s| (s.prn, s.constellation, s.az_deg, s.el_deg))
                    .collect();
                crate::ui::sim::show_sat_status(ui, "static_sat_table", &sats);
            }
        }
    });
}

#[cfg(test)]
mod tests {
    use super::show_static_map;
    use crate::app::MyApp;
    use eframe::egui;

    #[test]
    fn wheel_over_map_changes_zoom() {
        let ctx = egui::Context::default();
        let mut app = MyApp::default();
        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let render = |app: &mut MyApp, events| {
            drop(ctx.run(input(events), |ctx| {
                egui::CentralPanel::default().show(ctx, |ui| show_static_map(app, ui));
            }));
        };
        render(
            &mut app,
            vec![egui::Event::PointerMoved(egui::pos2(400.0, 300.0))],
        );
        let before = app.sim_static_map_memory.zoom();
        render(
            &mut app,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Point,
                delta: egui::vec2(0.0, 120.0),
                modifiers: egui::Modifiers::NONE,
            }],
        );
        assert!(app.sim_static_map_memory.zoom() > before);
    }
}
