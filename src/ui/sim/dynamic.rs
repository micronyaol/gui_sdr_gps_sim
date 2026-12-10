//! Dynamic Mode tab - replays a route CSV and follows the simulated
//! position on a live map.

use crate::ui::language::{tr, tr_format};
use eframe::egui;
use egui_extras::Column;
use walkers::{Map, lat_lon};

use crate::app::MyApp;
use crate::map_plugin::{RouteLinePlugin, WaypointMarkerPlugin};
use crate::ui::sim::settings::sim_file_row;
use crate::ui::widgets::{
    add_map_zoom_controls, format_duration, group_full_width, map_split, section_title,
};

pub(crate) fn show_sim_dynamic_tab(app: &mut MyApp, ui: &mut egui::Ui) {
    app.load_library();
    map_split(
        ui,
        "sim_dynamic_map_split",
        app,
        show_dynamic_map,
        show_dynamic_controls,
    );
}

fn show_dynamic_map(app: &mut MyApp, ui: &mut egui::Ui) {
    // ── Route preview / live-tracking map ─────────────────────────────────────
    {
        let state = match app.sim_state.lock() {
            Ok(g) => g.clone(),
            Err(_) => crate::simulator::SimState::default(),
        };
        let running =
            app.sim_thread.is_some() || state.status == crate::simulator::SimStatus::Running;

        // Compute the current geographic position from simulation progress.
        let current_pos: Option<walkers::Position> = if running || state.total_steps > 0 {
            interpolate_route_pos(
                &app.sim_lib_route_points,
                state.current_step,
                state.total_steps,
            )
        } else {
            None
        };

        // While running, keep the map centred on the moving marker.
        if running {
            if let Some(pos) = current_pos {
                app.sim_lib_map_memory.center_at(pos);
            }
        }

        if app.sim_lib_map_tiles.is_none() {
            app.sim_lib_map_tiles = Some(crate::ui::widgets::new_map_tiles(ui.ctx()));
        }

        let route_pts: Vec<walkers::Position> = app.sim_lib_route_points.clone();
        let marker_pts: Vec<(walkers::Position, egui::Color32)> = current_pos
            .map(|p| vec![(p, egui::Color32::from_rgb(0, 180, 255))])
            .unwrap_or_default();

        let map = Map::new(
            app.sim_lib_map_tiles
                .as_mut()
                .map(|t| t as &mut dyn walkers::Tiles),
            &mut app.sim_lib_map_memory,
            app.sim_lib_route_points
                .first()
                .copied()
                .unwrap_or_else(|| lat_lon(52.37308687621991, 4.893432625781817)),
        )
        .zoom_gesture(true)
        .zoom_with_ctrl(false)
        .panning(false)
        .with_plugin(RouteLinePlugin { points: &route_pts })
        .with_plugin(WaypointMarkerPlugin {
            markers: &marker_pts,
        });

        let map_response = ui.add_sized(ui.available_size(), map);
        add_map_zoom_controls(
            ui,
            map_response.rect,
            "sim_dyn_map_zoom",
            &mut app.sim_lib_map_memory,
        );
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "dynamic tab: RINEX file group, route library table, map preview with live position, control buttons, and status panel"
)]
fn show_dynamic_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    use std::sync::atomic::Ordering;

    // Ensure the library is loaded (no-op after first call).
    app.load_library();

    ui.add_space(4.0);

    // ── Input files ──────────────────────────────────────────────────────────
    group_full_width(ui, |ui| {
        section_title(ui, ("Input Files", "Входные файлы"));

        let label = tr(ui, "Route CSV", "Файл маршрута (CSV)");
        if sim_file_row(
            ui,
            label,
            &app.sim_motion_path,
            app.sim_motion_dialog.is_some(),
        ) {
            app.sim_motion_dialog = Some(crate::simulator::open_file_dialog(
                tr(
                    ui,
                    "Select Route CSV (ECEF coordinates)",
                    "Выберите файл маршрута (CSV, координаты ECEF)",
                ),
                &[(tr(ui, "CSV files", "Файлы CSV"), &["csv"])],
                crate::paths::route_dir().ok(),
            ));
        }
    });

    ui.add_space(6.0);

    // ── Route library ─────────────────────────────────────────────────────────
    let running = app.sim_thread.is_some();
    ui.add_enabled_ui(!running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("Route Library", "Библиотека маршрутов"));

            if app.library.is_empty() {
                ui.label(
                    egui::RichText::new(tr(
                        ui,
                        "No routes in the library. Open Route Library to look for saved routes.",
                        "В библиотеке пока нет маршрутов. Чтобы найти сохранённые маршруты, \
                         откройте раздел «Библиотека маршрутов».",
                    ))
                    .weak(),
                );
            } else {
                let mut route_to_load: Option<usize> = None;

                egui::ScrollArea::vertical()
                    .id_salt("sim_dyn_lib_scroll")
                    .max_height(160.0)
                    .show(ui, |ui| {
                        egui_extras::TableBuilder::new(ui)
                            .column(Column::initial(160.0).at_least(100.0)) // Name
                            .column(Column::initial(90.0).at_least(70.0)) // Distance
                            .column(Column::initial(90.0).at_least(70.0)) // Duration
                            .column(Column::initial(90.0).at_least(70.0)) // Velocity
                            .sense(egui::Sense::click())
                            .resizable(true)
                            .striped(true)
                            .header(22.0, |mut row| {
                                row.col(|ui| {
                                    ui.strong(tr(ui, "Route Name", "Маршрут"));
                                });
                                row.col(|ui| {
                                    ui.strong(tr(ui, "Distance", "Расстояние"));
                                });
                                row.col(|ui| {
                                    ui.strong(tr(ui, "Duration", "Длительность"));
                                });
                                row.col(|ui| {
                                    ui.strong(tr(ui, "Velocity", "Скорость"));
                                });
                            })
                            .body(|mut body| {
                                for (i, entry) in app.library.iter().enumerate() {
                                    body.row(22.0, |mut row| {
                                        row.set_selected(app.sim_lib_selected_row == Some(i));
                                        row.col(|ui| {
                                            ui.label(&entry.name);
                                        });
                                        row.col(|ui| {
                                            ui.label(tr_format!(
                                                ui,
                                                "{:.2} km",
                                                "{:.2} км",
                                                entry.distance_m / 1000.0
                                            ));
                                        });
                                        row.col(|ui| {
                                            ui.label(format_duration(entry.duration_s));
                                        });
                                        row.col(|ui| {
                                            ui.label(tr_format!(
                                                ui,
                                                "{:.1} km/h",
                                                "{:.1} км/ч",
                                                entry.velocity_kmh
                                            ));
                                        });
                                        if row.response().clicked() {
                                            route_to_load = Some(i);
                                        }
                                    });
                                }
                            });
                    });

                if let Some(i) = route_to_load {
                    app.sim_lib_selected_row = Some(i);
                    app.load_sim_lib_route(i);
                }
            }
        });
    });

    ui.add_space(6.0);

    // ── Control buttons ──────────────────────────────────────────────────────
    ui.horizontal(|ui| {
        if running {
            let paused = app.sim_pause_flag.load(Ordering::Relaxed);
            let pause_label = if paused {
                egui::RichText::new(tr(ui, "  ▶  Resume  ", "  ▶  Продолжить  ")).size(15.0)
            } else {
                egui::RichText::new(tr(ui, "  ⏸  Pause  ", "  ⏸  Пауза  ")).size(15.0)
            };
            if ui
                .button(pause_label)
                .on_hover_text(if paused {
                    tr(
                        ui,
                        "Resume route playback from the current position.",
                        "Продолжить движение с текущей точки.",
                    )
                } else {
                    tr(
                        ui,
                        "Pause the route: hold position and keep transmitting GPS signal.",
                        "Приостановить движение, продолжая передачу сигнала GPS из текущей точки.",
                    )
                })
                .clicked()
            {
                app.sim_pause_flag.store(!paused, Ordering::Relaxed);
            }
        }
    });

    ui.add_space(8.0);

    // ── Status panel ─────────────────────────────────────────────────────────
    group_full_width(ui, |ui| {
        section_title(ui, ("Status", "Состояние"));

        let state = match app.sim_state.lock() {
            Ok(guard) => guard.clone(),
            Err(_) => crate::simulator::SimState::default(),
        };

        let paused = app.sim_pause_flag.load(Ordering::Relaxed);
        super::show_status(ui, &state, crate::app::SimTab::Dynamic, paused);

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
            "Simulation progress: elapsed time / total route duration.",
            "Ход симуляции: прошедшее время / длительность маршрута.",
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
                crate::ui::sim::show_sat_status(ui, "dyn_sat_table", &sats);
            }
        }
    });
}

/// Interpolates along `points` by arc length based on `current_step / total_steps`.
///
/// Builds a cumulative distance table so the progress fraction maps to actual
/// distance along the route rather than to array index. This is required because
/// Routing-service waypoints are not evenly spaced: dense urban areas have many short
/// segments close together, so a naive index-based mapping makes the marker
/// appear to crawl there and race through sparse rural sections.
///
/// Returns `None` when `points` is empty or `total_steps` is zero.
pub(crate) fn interpolate_route_pos(
    points: &[walkers::Position],
    current_step: usize,
    total_steps: usize,
) -> Option<walkers::Position> {
    if points.is_empty() || total_steps == 0 {
        return None;
    }
    if points.len() == 1 {
        return points.first().copied();
    }

    // Cumulative arc-length table (one entry per waypoint).
    // Uses an equirectangular approximation — accurate enough for a map marker.
    let mut cum: Vec<f64> = Vec::with_capacity(points.len());
    cum.push(0.0);
    for w in points.windows(2) {
        if let [a, b] = w {
            let dlat = b.y() - a.y();
            // Longitude degrees shrink with latitude → correct with cos(mid_lat).
            let dlon = (b.x() - a.x()) * ((a.y() + b.y()) * 0.5).to_radians().cos();
            let prev = cum.last().copied().unwrap_or(0.0);
            cum.push(prev + dlat.hypot(dlon));
        }
    }

    let total = cum.last().copied().unwrap_or(0.0);
    if total == 0.0 {
        return points.first().copied();
    }

    #[expect(
        clippy::cast_precision_loss,
        reason = "step counts fit in f64 without meaningful precision loss at realistic route lengths"
    )]
    let target = (current_step as f64 / total_steps as f64).clamp(0.0, 1.0) * total;

    // Binary-search for the segment that straddles `target`.
    let i = cum
        .partition_point(|&d| d <= target)
        .saturating_sub(1)
        .min(points.len() - 2);

    let (Some(a), Some(b)) = (points.get(i), points.get(i + 1)) else {
        return points.last().copied();
    };
    let seg_len = cum.get(i + 1).copied().unwrap_or(0.0) - cum.get(i).copied().unwrap_or(0.0);
    let frac = if seg_len > 0.0 {
        (target - cum.get(i).copied().unwrap_or(0.0)) / seg_len
    } else {
        0.0
    };

    Some(lat_lon(
        a.y() + (b.y() - a.y()) * frac,
        a.x() + (b.x() - a.x()) * frac,
    ))
}
