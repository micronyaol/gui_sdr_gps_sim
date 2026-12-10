//! Interactive Mode tab - live steering via a compass dial and speed sliders.

use crate::ui::language::{tr, tr_format};
use eframe::egui;
use walkers::{Map, lat_lon};

use crate::app::MyApp;
use crate::map_plugin::{ClickCapturePlugin, WaypointMarkerPlugin};
use crate::ui::widgets::{
    add_map_zoom_controls, group_full_width, map_position, map_split, section_title,
};

/// Compute the initial bearing (degrees, 0–360) from one geographic point to another.
pub(crate) fn geodetic_bearing(from_lat: f64, from_lon: f64, to_lat: f64, to_lon: f64) -> f64 {
    let lat1 = from_lat.to_radians();
    let lat2 = to_lat.to_radians();
    let dlon = (to_lon - from_lon).to_radians();
    let y = dlon.sin() * lat2.cos();
    let x = lat1.cos() * lat2.sin() - lat1.sin() * lat2.cos() * dlon.cos();
    y.atan2(x).to_degrees().rem_euclid(360.0)
}

/// Draws an interactive compass-rose bearing dial.
///
/// The filled dot on the circle perimeter represents the current heading; the
/// user can drag it (or click anywhere on the circle) to set a new bearing.
/// The current bearing value is painted in the centre.
///
/// Returns `true` when the user has changed the bearing this frame.
pub(crate) fn bearing_dial(ui: &mut egui::Ui, bearing_deg: &mut f64, enabled: bool) -> bool {
    let sense = if enabled {
        egui::Sense::click_and_drag()
    } else {
        egui::Sense::hover()
    };
    let (rect, response) = ui.allocate_exact_size(egui::Vec2::splat(140.0), sense);

    if ui.is_rect_visible(rect) {
        let painter = ui.painter_at(rect);
        let center = rect.center();
        let r = rect.width().min(rect.height()) * 0.45;

        let (ring_col, dot_col, text_col, card_col) = if enabled {
            (
                egui::Color32::from_gray(140),
                egui::Color32::from_rgb(70, 150, 255),
                egui::Color32::WHITE,
                egui::Color32::from_gray(190),
            )
        } else {
            (
                egui::Color32::from_gray(70),
                egui::Color32::from_gray(100),
                egui::Color32::from_gray(120),
                egui::Color32::from_gray(100),
            )
        };

        // Background fill and outer ring.
        painter.circle_filled(center, r + 2.0, egui::Color32::from_gray(28));
        painter.circle_stroke(center, r, egui::Stroke::new(2.0, ring_col));

        // Cardinal tick marks and labels (N / E / S / W).
        for (label, deg) in [
            (tr(ui, "N", "С"), 0.0_f64),
            (tr(ui, "E", "В"), 90.0),
            (tr(ui, "S", "Ю"), 180.0),
            (tr(ui, "W", "З"), 270.0),
        ] {
            let rad = deg.to_radians();
            let sdx = rad.sin() as f32;
            let sdy = (-rad.cos()) as f32;
            painter.line_segment(
                [
                    center + egui::vec2(sdx * (r - 8.0), sdy * (r - 8.0)),
                    center + egui::vec2(sdx * r, sdy * r),
                ],
                egui::Stroke::new(1.5, ring_col),
            );
            painter.text(
                center + egui::vec2(sdx * (r - 19.0), sdy * (r - 19.0)),
                egui::Align2::CENTER_CENTER,
                label,
                egui::FontId::proportional(10.0),
                card_col,
            );
        }

        // Bearing indicator: line from centre to dot on perimeter.
        let b_rad = bearing_deg.to_radians();
        let dot = center + egui::vec2((b_rad.sin() as f32) * r, ((-b_rad.cos()) as f32) * r);
        painter.line_segment([center, dot], egui::Stroke::new(2.0, dot_col));
        painter.circle_filled(dot, 7.0, dot_col);

        // Bearing value in the centre.
        painter.text(
            center,
            egui::Align2::CENTER_CENTER,
            format!("{:.1}°", *bearing_deg),
            egui::FontId::monospace(13.0),
            text_col,
        );
    }

    // Interaction: drag or click anywhere on the dial → recompute bearing.
    let mut changed = false;
    if enabled && (response.dragged() || response.clicked()) {
        if let Some(pos) = response.interact_pointer_pos() {
            let delta = pos - rect.center();
            if delta.length() > 4.0 {
                *bearing_deg = f64::from(delta.x)
                    .atan2(f64::from(-delta.y))
                    .to_degrees()
                    .rem_euclid(360.0);
                changed = true;
            }
        }
    }
    changed
}

pub(crate) fn show_sim_interactive_tab(app: &mut MyApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    map_split(
        ui,
        "sim_interactive_split",
        app,
        show_interactive_map,
        |app, ui| show_interactive_controls(app, ui, ctx),
    );
}

fn show_interactive_map(app: &mut MyApp, ui: &mut egui::Ui) {
    let running = app.sim_interactive_thread.is_some();
    // ── Live map ──────────────────────────────────────────────────────────────
    {
        let map_state = match app.sim_interactive_state.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => crate::simulator::SimState::default(),
        };

        let live_pos: Option<walkers::Position> =
            if map_state.lat_deg != 0.0 || map_state.lon_deg != 0.0 {
                Some(lat_lon(map_state.lat_deg, map_state.lon_deg))
            } else {
                None
            };

        let center_pos = live_pos.unwrap_or_else(|| {
            let lat = app
                .sim_interactive_lat
                .trim()
                .parse::<f64>()
                .unwrap_or(52.373_086);
            let lon = app
                .sim_interactive_lon
                .trim()
                .parse::<f64>()
                .unwrap_or(4.893_433);
            lat_lon(lat, lon)
        });

        // Follow live position while running.
        if running {
            if let Some(pos) = live_pos {
                app.sim_interactive_map_memory.center_at(pos);
            }
        }

        let selected_pos = if running {
            live_pos
        } else {
            app.sim_interactive_map_target = None;
            map_position(&app.sim_interactive_lat, &app.sim_interactive_lon)
        };
        let mut markers: Vec<(walkers::Position, egui::Color32)> = selected_pos
            .map(|p| vec![(p, egui::Color32::from_rgb(70, 150, 255))])
            .unwrap_or_default();
        if running {
            if let Some(target) = app.sim_interactive_map_target {
                markers.push((target, egui::Color32::from_rgb(255, 140, 0)));
            }
        }

        if app.sim_interactive_map_tiles.is_none() {
            app.sim_interactive_map_tiles = Some(crate::ui::widgets::new_map_tiles(ui.ctx()));
        }

        let map = Map::new(
            app.sim_interactive_map_tiles
                .as_mut()
                .map(|t| t as &mut dyn walkers::Tiles),
            &mut app.sim_interactive_map_memory,
            center_pos,
        )
        .zoom_gesture(true)
        .zoom_with_ctrl(false)
        .panning(false)
        .with_plugin(ClickCapturePlugin {
            out: &mut app.sim_interactive_map_clicked,
        })
        .with_plugin(WaypointMarkerPlugin { markers: &markers });

        let map_resp = ui.add_sized(ui.available_size(), map);
        add_map_zoom_controls(
            ui,
            map_resp.rect,
            "sim_interactive_map_zoom",
            &mut app.sim_interactive_map_memory,
        );

        // Handle map click.
        if let Some(click) = app.sim_interactive_map_clicked.take() {
            let to_lat = click.position.y();
            let to_lon = click.position.x();
            if running {
                app.sim_interactive_map_target = Some(click.position);
                // While running: steer toward the clicked point.
                let from_lat = if map_state.lat_deg != 0.0 {
                    map_state.lat_deg
                } else {
                    app.sim_interactive_lat.trim().parse().unwrap_or(0.0)
                };
                let from_lon = if map_state.lon_deg != 0.0 {
                    map_state.lon_deg
                } else {
                    app.sim_interactive_lon.trim().parse().unwrap_or(0.0)
                };
                #[expect(
                    clippy::unwrap_used,
                    reason = "mutex poison means a prior panic; best-effort bearing update"
                )]
                let mut ist = app.sim_interactive_istate.lock().unwrap();
                ist.bearing_deg = geodetic_bearing(from_lat, from_lon, to_lat, to_lon);
                if ist.speed_ms < 0.5 {
                    ist.speed_ms = 5.0;
                }
            } else {
                // Not running: always fill starting position with the clicked coordinates.
                app.sim_interactive_lat = format!("{to_lat:.6}");
                app.sim_interactive_lon = format!("{to_lon:.6}");
            }
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "interactive tab: RINEX picker, position, motion buttons, map widget, controls, status, satellite table"
)]
fn show_interactive_controls(app: &mut MyApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    let running = app.sim_interactive_thread.is_some();

    // ── Process key events while running ─────────────────────────────────────
    if running {
        #[expect(
            clippy::unwrap_used,
            reason = "mutex poison means a prior panic; best-effort key update"
        )]
        let mut ist = app.sim_interactive_istate.lock().unwrap();
        ctx.input(|i| {
            // Bearing (A = left / D = right), continuous while key is held.
            if i.key_down(egui::Key::A) {
                ist.bearing_deg -= 1.0;
            }
            if i.key_down(egui::Key::D) {
                ist.bearing_deg += 1.0;
            }
            ist.bearing_deg = ist.bearing_deg.rem_euclid(360.0);

            // Speed (E = faster / Q = slower), per key-press.
            if i.key_pressed(egui::Key::E) {
                ist.speed_ms += 1.0;
            }
            if i.key_pressed(egui::Key::Q) {
                ist.speed_ms = (ist.speed_ms - 1.0).max(0.0);
            }

            // Vertical speed (W = up / S = down), per key-press.
            if i.key_pressed(egui::Key::W) {
                ist.vert_speed_ms += 1.0;
            }
            if i.key_pressed(egui::Key::S) {
                ist.vert_speed_ms -= 1.0;
            }

            // Stop (X key).
            if i.key_pressed(egui::Key::X) {
                app.sim_interactive_stop_flag
                    .store(true, std::sync::atomic::Ordering::Relaxed);
            }
        });
    }

    ui.add_space(4.0);

    // ── Starting position ─────────────────────────────────────────────────────
    ui.add_enabled_ui(!running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("Starting Position", "Начальное положение"));

            ui.horizontal(|ui| {
                ui.label(tr(ui, "Latitude (°): ", "Широта (°): "));
                ui.text_edit_singleline(&mut app.sim_interactive_lat)
                    .on_hover_text(tr(
                        ui,
                        "WGS-84 latitude in decimal degrees, e.g. 52.3702",
                        "Широта WGS-84 в десятичных градусах, например 52.3702.",
                    ));
            });
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Longitude (°):", "Долгота (°):"));
                ui.text_edit_singleline(&mut app.sim_interactive_lon)
                    .on_hover_text(tr(
                        ui,
                        "WGS-84 longitude in decimal degrees, e.g. 4.8952",
                        "Долгота WGS-84 в десятичных градусах, например 4.8952.",
                    ));
            });
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Altitude (m): ", "Высота (м): "));
                ui.text_edit_singleline(&mut app.sim_interactive_alt)
                    .on_hover_text(tr(
                        ui,
                        "Height above WGS-84 ellipsoid in metres",
                        "Высота над эллипсоидом WGS-84 в метрах.",
                    ));
            });
        });
    });

    ui.add_space(8.0);

    // ── Motion controls ───────────────────────────────────────────────────────
    {
        // Snapshot taken after keyboard processing so the widgets show
        // keyboard-updated values each frame.
        #[expect(
            clippy::unwrap_used,
            reason = "mutex poison means a prior panic; best-effort display"
        )]
        let ist_snap = app.sim_interactive_istate.lock().unwrap().clone();

        let mut bearing_deg = ist_snap.bearing_deg;
        let mut speed_kmh = ist_snap.speed_ms * 3.6;
        let mut vert_speed_ms = ist_snap.vert_speed_ms;
        let mut stop_motion = false;

        let mut bearing_changed = false;
        let mut speed_changed = false;
        let mut vert_changed = false;

        group_full_width(ui, |ui| {
            section_title(ui, ("Motion Controls", "Управление движением"));

            ui.horizontal(|ui| {
                // ── Bearing dial (left) ───────────────────────────────────────
                ui.vertical(|ui| {
                    ui.label(tr(ui, "Bearing", "Курс"));
                    if bearing_dial(ui, &mut bearing_deg, running) {
                        bearing_changed = true;
                    }
                });

                ui.add_space(16.0);

                // ── Speed + vertical sliders (right) ──────────────────────────
                ui.vertical(|ui| {
                    ui.label(tr(ui, "Speed:", "Скорость:"));
                    if ui
                        .add_enabled(
                            running,
                            egui::Slider::new(&mut speed_kmh, 0.0..=300.0)
                                .suffix(tr(ui, " km/h", " км/ч")),
                        )
                        .changed()
                    {
                        speed_changed = true;
                    }

                    ui.add_space(8.0);

                    ui.label(tr(ui, "Vertical speed:", "Вертикальная скорость:"));
                    if ui
                        .add_enabled(
                            running,
                            egui::Slider::new(&mut vert_speed_ms, -50.0..=50.0)
                                .suffix(tr(ui, " m/s", " м/с")),
                        )
                        .changed()
                    {
                        vert_changed = true;
                    }

                    ui.add_space(12.0);

                    if ui
                        .add_enabled(
                            running,
                            egui::Button::new(tr(
                                ui,
                                "■  Stop all motion",
                                "■  Остановить движение",
                            )),
                        )
                        .on_hover_text(tr(
                            ui,
                            "Set speed and vertical speed to zero.",
                            "Обнулить горизонтальную и вертикальную скорость.",
                        ))
                        .clicked()
                    {
                        stop_motion = true;
                    }
                });
            });

            ui.add_space(4.0);
            ui.label(
                egui::RichText::new(tr(ui,
                    "Keyboard: A/D = bearing ±1°, E/Q = speed ±1 m/s, W/S = vertical ±1 m/s",
                    "Клавиши: A/D — курс ±1°, E/Q — скорость ±1 м/с, W/S — вертикальная скорость ±1 м/с",
                ))
                .small()
                .weak(),
            );
        });

        // Apply widget-driven changes to the shared motion state.
        if running && (bearing_changed || speed_changed || vert_changed || stop_motion) {
            #[expect(
                clippy::unwrap_used,
                reason = "mutex poison means a prior panic; best-effort motion update"
            )]
            let mut ist = app.sim_interactive_istate.lock().unwrap();
            if bearing_changed {
                ist.bearing_deg = bearing_deg;
            }
            if speed_changed {
                ist.speed_ms = speed_kmh / 3.6;
            }
            if vert_changed {
                ist.vert_speed_ms = vert_speed_ms;
            }
            if stop_motion {
                ist.speed_ms = 0.0;
                ist.vert_speed_ms = 0.0;
            }
        }
    }

    ui.add_space(8.0);

    // ── Control buttons ───────────────────────────────────────────────────────
    let lat_ok = !app.sim_interactive_lat.trim().is_empty()
        && app.sim_interactive_lat.trim().parse::<f64>().is_ok();
    let lon_ok = !app.sim_interactive_lon.trim().is_empty()
        && app.sim_interactive_lon.trim().parse::<f64>().is_ok();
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

    // ── Status panel ─────────────────────────────────────────────────────────
    group_full_width(ui, |ui| {
        section_title(ui, ("Status", "Состояние"));

        let state = match app.sim_interactive_state.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => crate::simulator::SimState::default(),
        };

        super::show_status(ui, &state, crate::app::SimTab::Interactive, false);

        let progress = if state.total_steps > 0 {
            state.current_step as f32 / state.total_steps as f32
        } else {
            0.0
        };
        ui.add(
            egui::ProgressBar::new(progress)
                .text(tr_format!(
                    ui,
                    "{:.0} s elapsed",
                    "Прошло {:.0} с",
                    state.current_step as f64 / 10.0
                ))
                .desired_width(500.0),
        )
        .on_hover_text(tr(
            ui,
            "Simulation time elapsed since start.",
            "Время с начала симуляции.",
        ));

        ui.label(tr_format!(
            ui,
            "Bytes transmitted: {:.2} MB",
            "Передано данных: {:.2} МБ",
            state.bytes_sent as f64 / 1_000_000.0,
        ));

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
            crate::ui::sim::show_sat_status(ui, "interactive_sat_table", &sats);
        }
    });
}
