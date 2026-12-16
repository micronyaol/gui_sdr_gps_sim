//! UI rendering: menu bar, navigation sidebar, and all page views.
//!
//! The public entry point is [`update`], called every frame by `MyApp`'s
//! `eframe::App` implementation.  Everything below it is split by page: one
//! module per screen, plus [`chrome`] for the surrounding menu and sidebar, and
//! [`widgets`] for helpers shared between pages.

pub(crate) mod chrome;
pub(crate) mod fonts;
pub(crate) mod language;
pub(crate) mod library;
pub(crate) mod route;
pub(crate) mod sim;
pub(crate) mod waypoints;
pub(crate) mod widgets;

use eframe::egui;

use crate::app::{AppStatus, MyApp, RinexDownloadEvent, UiError};
use crate::ui::chrome::{show_central_panel, show_nav_panel};
use crate::ui::language::{language as ui_language, tr, tr_format};
use crate::ui::widgets::status_message;

/// Main render entry point, called every frame by `eframe::App::ui`.
#[expect(
    clippy::too_many_lines,
    reason = "top-level update polls multiple independent background tasks and then delegates to page renderers"
)]
pub fn update(app: &mut MyApp, root_ui: &mut egui::Ui) {
    let ctx = root_ui.ctx().clone();
    app.clear_missing_rinex();
    app.update_state.poll();
    app.poll_hackrf_check();
    if app.hackrf_check.scan_rx.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }
    if app.update_state.is_busy() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    if !app.initial_window_fit_v2_done {
        if !app.initial_window_fit_started {
            ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(true));
            app.initial_window_fit_started = true;
            ctx.request_repaint();
        } else {
            let geometry = ctx.input(|input| {
                let viewport = input.viewport();
                (viewport.maximized == Some(true))
                    .then_some((viewport.monitor_size?, viewport.outer_rect?))
            });
            if let Some((monitor, outer)) = geometry.filter(|(monitor, _)| {
                monitor.x.is_finite() && monitor.y.is_finite() && monitor.x > 0.0 && monitor.y > 0.0
            }) {
                let size = egui::vec2((monitor.x * 0.7).min(1100.0), (monitor.y * 0.7).min(750.0));
                let position = outer.min + (monitor - size) * 0.5;
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(false));
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(size));
                ctx.send_viewport_cmd(egui::ViewportCommand::OuterPosition(position));
                app.initial_window_fit_v2_done = true;
            } else {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    } else if !app.restored_window_size_checked {
        let geometry = ctx.input(|input| {
            let viewport = input.viewport();
            if viewport.minimized == Some(true) || viewport.maximized == Some(true) {
                return None;
            }
            let monitor = viewport.monitor_size?;
            if !monitor.x.is_finite()
                || !monitor.y.is_finite()
                || monitor.x <= 0.0
                || monitor.y <= 0.0
            {
                return None;
            }
            Some((viewport.inner_rect?.size(), monitor))
        });
        if let Some((size, monitor)) = geometry {
            if let Some(corrected) = corrected_window_size(size, monitor) {
                ctx.send_viewport_cmd(egui::ViewportCommand::InnerSize(corrected));
            }
            app.restored_window_size_checked = true;
        } else if ctx.input(|input| {
            let viewport = input.viewport();
            viewport.minimized != Some(true) && viewport.maximized != Some(true)
        }) {
            ctx.request_repaint_after(std::time::Duration::from_millis(100));
        }
    }
    if let Some(rx) = &app.location_lookup {
        match rx.try_recv() {
            Ok(Ok((lat, lon))) => {
                app.initial_map_location = Some((lat, lon));
                app.initial_map_lookup_pending = false;
                app.initialize_lookup_map_view(walkers::lat_lon(lat, lon));
                app.location_lookup = None;
            }
            Ok(Err(error)) => {
                log::warn!("IP location lookup failed: {error}");
                app.location_error = Some(UiError::new(
                    "Could not determine the initial map location from IP.",
                    "Не удалось определить начальное положение карты по IP.",
                ));
                app.initialize_world_map_view();
                app.location_lookup = None;
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                log::warn!("IP location lookup stopped unexpectedly");
                app.location_error = Some(UiError::new(
                    "IP location lookup stopped unexpectedly.",
                    "Определение местоположения по IP неожиданно остановлено.",
                ));
                app.initialize_world_map_view();
                app.location_lookup = None;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
    }
    if !app.map_startup_checked && app.location_lookup.is_none() {
        app.map_startup_checked = true;
        app.map_stale = crate::offline_map::is_stale();
        if crate::offline_map::downloaded_at().is_none() && app.map_download.is_none() {
            app.download_offline_map(false, true);
        }
    }
    // Poll the background pipeline task for a finished result.
    if let Ok(result) = app.result_rx.try_recv() {
        app.status = match result {
            Ok(count) => {
                // A new CSV was written — refresh the route library so the new
                // entry appears immediately on the ManageUmfRoutes page.
                app.library_loaded = false;
                app.load_library();
                app.scan_library();
                AppStatus::Done(count)
            }
            Err(msg) => AppStatus::Error(UiError::diagnostic(msg, "Не удалось построить маршрут")),
        };
    }

    // Keep repainting while the pipeline is running so the spinner stays live.
    if matches!(app.status, AppStatus::Working) {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    // Poll the GeoJSON file-dialog for the route creator page.
    if let Some(rx) = &app.route_geojson_dialog
        && let Ok(path) = rx.try_recv()
    {
        app.route_geojson_path = path;
        app.route_geojson_dialog = None;
    }

    // ── GPS Simulator bookkeeping ────────────────────────────────────────────

    // Poll pending file-dialog results.
    if let Some(rx) = &app.sim_iq_dialog
        && let Ok(path) = rx.try_recv()
    {
        if let Some(path) = path {
            app.sim_iq_file_path = path.display().to_string();
        }
        app.sim_iq_dialog = None;
    }
    if let Some(rx) = &app.sim_portapack_c8_dialog
        && let Ok(path) = rx.try_recv()
    {
        if let Some(path) = path {
            app.sim_portapack_c8_path = path.display().to_string();
        }
        app.sim_portapack_c8_dialog = None;
    }
    if let Some(rx) = &app.sim_rinex_dialog
        && let Ok(path) = rx.try_recv()
    {
        if let Some(path) = path {
            app.analyze_rinex(path, true);
        }
        app.sim_rinex_dialog = None;
    }
    if let Some(rx) = &app.sim_motion_dialog
        && let Ok(path) = rx.try_recv()
    {
        app.sim_motion_path = path;
        app.sim_motion_dialog = None;
    }

    // Poll the GPX/KML import dialog.
    if let Some(rx) = &app.draw_import_dialog
        && let Ok(maybe_path) = rx.try_recv()
    {
        app.draw_import_dialog = None;
        if let Some(path) = maybe_path {
            match crate::import::load_route_file(&path) {
                Ok(points) => {
                    app.draw_route_points = points
                        .into_iter()
                        .map(|[lat, lon]| walkers::lat_lon(lat, lon))
                        .collect();
                    if let Some(first) = app.draw_route_points.first() {
                        app.draw_map_memory.center_at(*first);
                    }
                    app.draw_import_path = Some(path);
                    app.draw_route_status = None;
                }
                Err(e) => {
                    app.draw_route_status =
                        Some(UiError::diagnostic(e, "Не удалось импортировать маршрут"));
                }
            }
        }
    }

    // Keep repainting while any file-dialog is open so the result is picked
    // up immediately when the OS dialog closes (egui receives no input events
    // while a native dialog has focus).
    if app.sim_iq_dialog.is_some()
        || app.sim_rinex_dialog.is_some()
        || app.sim_motion_dialog.is_some()
        || app.route_geojson_dialog.is_some()
        || app.draw_import_dialog.is_some()
    {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    }

    // Poll a pending RINEX download task.
    let mut download_finished = None;
    let mut download_disconnected = false;
    if let Some(rx) = &app.sim_rinex_download {
        loop {
            match rx.try_recv() {
                Ok(RinexDownloadEvent::Progress { downloaded, total }) => {
                    app.sim_rinex_progress = (total > 0)
                        .then(|| (downloaded as f64 / total as f64).clamp(0.0, 1.0) as f32);
                }
                Ok(RinexDownloadEvent::Finished {
                    result,
                    initialize_constellations,
                }) => {
                    download_finished = Some((result, initialize_constellations));
                    break;
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => break,
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                    download_disconnected = true;
                    break;
                }
            }
        }
    }
    if let Some((result, initialize_constellations)) = download_finished {
        app.sim_rinex_download = None;
        app.sim_rinex_progress = None;
        match result {
            Ok(path) => app.analyze_rinex(path, initialize_constellations),
            Err(error) => {
                app.sim_rinex_dl_error =
                    Some(UiError::diagnostic(error, "Не удалось скачать файл RINEX"));
            }
        }
        ctx.request_repaint();
    } else if download_disconnected {
        app.sim_rinex_download = None;
        app.sim_rinex_progress = None;
        app.sim_rinex_dl_error = Some(UiError::new(
            "RINEX download stopped unexpectedly",
            "Загрузка файла RINEX неожиданно прервалась.",
        ));
        ctx.request_repaint();
    }
    if app.sim_rinex_download.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }

    poll_map_download(app, &ctx);

    if let Some(rx) = &app.sim_rinex_analysis {
        match rx.try_recv() {
            Ok(Ok(selection)) => {
                app.apply_rinex_selection(selection);
                app.sim_rinex_analysis = None;
                ctx.request_repaint();
            }
            Ok(Err(error)) => {
                app.sim_rinex_stale = Some(true);
                app.sim_rinex_dl_error = Some(UiError::new(
                    format!("Could not analyze RINEX file: {error}"),
                    format!("Не удалось проанализировать файл RINEX: {error}"),
                ));
                app.sim_rinex_analysis = None;
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                app.sim_rinex_stale = Some(true);
                app.sim_rinex_dl_error = Some(UiError::new(
                    "RINEX analysis stopped unexpectedly",
                    "Анализ файла RINEX неожиданно прервался.",
                ));
                app.sim_rinex_analysis = None;
                ctx.request_repaint();
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
            }
        }
    }

    // Clean up a finished simulation thread.
    if app
        .sim_thread
        .as_ref()
        .map(|h| h.is_finished())
        .unwrap_or(false)
        && let Some(h) = app.sim_thread.take()
    {
        h.join().ok();
    }

    // Keep repainting while the simulation thread is alive.
    // Using thread existence (not status) so the final cleanup repaint still
    // fires after the worker sets status=Stopped/Done but before it returns.
    if app.sim_thread.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }

    // ── Static GPS Simulator bookkeeping ─────────────────────────────────────

    // Clean up a finished static simulation thread.
    if app
        .sim_static_thread
        .as_ref()
        .map(|h| h.is_finished())
        .unwrap_or(false)
        && let Some(h) = app.sim_static_thread.take()
    {
        h.join().ok();
    }

    // Keep repainting while the static simulation thread is alive.
    if app.sim_static_thread.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(150));
    }

    // ── Interactive GPS Simulator bookkeeping ─────────────────────────────────

    // Clean up a finished interactive simulation thread.
    if app
        .sim_interactive_thread
        .as_ref()
        .map(|h| h.is_finished())
        .unwrap_or(false)
        && let Some(h) = app.sim_interactive_thread.take()
    {
        h.join().ok();
    }

    // Keep repainting while the interactive simulation thread is alive.
    // Using thread existence (not status) ensures the cleanup repaint fires
    // even after the worker sets status=Stopped but before the thread returns.
    if app.sim_interactive_thread.is_some() {
        ctx.request_repaint_after(std::time::Duration::from_millis(100));
    }

    if let Some(delay) = app.poll_rinex_auto_update(std::time::Instant::now()) {
        ctx.request_repaint_after(delay);
    }

    ctx.set_theme(app.theme_preference);
    language::set_language(&ctx, app.language);
    update_map_theme(app, &ctx);
    disable_static_text_selection(root_ui);
    show_nav_panel(app, root_ui);
    show_status_bar(app, root_ui);
    show_central_panel(app, root_ui);
}

fn corrected_window_size(size: egui::Vec2, monitor: egui::Vec2) -> Option<egui::Vec2> {
    let minimum = egui::vec2(800.0, 600.0).min(monitor);
    if size.x < minimum.x || size.y < minimum.y {
        Some(size.max(minimum))
    } else {
        None
    }
}

fn poll_map_download(app: &mut MyApp, ctx: &egui::Context) {
    use crate::offline_map::MapDownloadEvent;

    let Some(rx) = &app.map_download else {
        return;
    };
    let mut finished = None;
    loop {
        match rx.try_recv() {
            Ok(MapDownloadEvent::Progress { done, total }) => {
                app.map_progress =
                    (total > 0).then(|| (done as f32 / total as f32).clamp(0.0, 1.0));
            }
            Ok(MapDownloadEvent::Finished(result)) => {
                finished = Some(result);
                break;
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => break,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                finished = Some(Err("Map download stopped unexpectedly".to_owned()));
                break;
            }
        }
    }
    if let Some(result) = finished {
        app.map_download = None;
        app.map_download_cancel = None;
        app.map_progress = None;
        app.map_stale = crate::offline_map::is_stale();
        if let Err(error) = result {
            app.map_error = Some(UiError::diagnostic(error, "Не удалось скачать карту"));
        }
        ctx.request_repaint();
    } else {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "status bar lays out RINEX, map and simulator status in one closure"
)]
fn show_status_bar(app: &mut MyApp, root_ui: &mut egui::Ui) {
    egui::Panel::bottom("app_status_bar")
        .resizable(false)
        .show(root_ui, |ui| {
            if ui.available_width() <= ui.spacing().item_spacing.x {
                return;
            }
            ui.columns(2, |columns| {
                let [left, right] = columns else {
                    return;
                };
                left.horizontal_wrapped(|ui| {
                    let mut has_status = false;
                    let lang = ui_language(ui);
                    let simulation_running = app.sim_thread.is_some()
                        || app.sim_static_thread.is_some()
                        || app.sim_interactive_thread.is_some();
                    if simulation_running {
                        crate::ui::sim::show_output_summary(ui, app);
                        has_status = true;
                    }
                    if let Some(error) = &app.portable_error {
                        if has_status {
                            ui.separator();
                        }
                        status_message(ui, error.text(lang), egui::Color32::RED);
                        has_status = true;
                    }
                    if let Some(error) = &app.location_error {
                        if has_status {
                            ui.separator();
                        }
                        status_message(ui, error.text(lang), egui::Color32::RED);
                        has_status = true;
                    }
                    if let Some(error) = &app.sim_rinex_dl_error {
                        if has_status {
                            ui.separator();
                        }
                        status_message(
                            ui,
                            format!("RINEX: {}", error.text(lang)),
                            egui::Color32::RED,
                        );
                        has_status = true;
                    }
                    if let Some(error) = &app.map_error {
                        if has_status {
                            ui.separator();
                        }
                        status_message(
                            ui,
                            tr_format!(ui, "Map: {}", "Карта: {}", error.text(lang)),
                            egui::Color32::RED,
                        );
                        has_status = true;
                    }
                    if let Some(error) = &app.draw_route_status {
                        if has_status {
                            ui.separator();
                        }
                        status_message(
                            ui,
                            tr_format!(
                                ui,
                                "Route import: {}",
                                "Импорт маршрута: {}",
                                error.text(lang)
                            ),
                            egui::Color32::RED,
                        );
                        has_status = true;
                    }
                    if let AppStatus::Error(error) = &app.status {
                        if has_status {
                            ui.separator();
                        }
                        status_message(
                            ui,
                            tr_format!(ui, "Route: {}", "Маршрут: {}", error.text(lang)),
                            egui::Color32::RED,
                        );
                    }
                });
                right.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let mut has_status = app.sim_rinex_stale == Some(true);
                    if has_status {
                        let running = app.sim_thread.is_some()
                            || app.sim_static_thread.is_some()
                            || app.sim_interactive_thread.is_some();
                        let busy = app.rinex_busy();
                        let update_label = if busy {
                            tr(ui, "Updating…", "Обновление…")
                        } else {
                            tr(ui, "Update", "Обновить")
                        };
                        if ui
                            .add_enabled(!running && !busy, egui::Button::new(update_label))
                            .clicked()
                        {
                            app.update_rinex();
                        }
                        ui.colored_label(
                            egui::Color32::GOLD,
                            tr(
                                ui,
                                "RINEX data is missing or out of date",
                                "Данные RINEX отсутствуют или устарели",
                            ),
                        );
                        has_status = true;
                    }
                    if app.sim_rinex_download.is_some() {
                        if has_status {
                            ui.separator();
                        }
                        if let Some(progress) = app.sim_rinex_progress {
                            ui.add(
                                egui::ProgressBar::new(progress)
                                    .desired_width(100.0)
                                    .show_percentage(),
                            );
                        } else {
                            ui.label(tr(ui, "Downloading…", "Загрузка…"));
                        }
                        has_status = true;
                    } else if app.sim_rinex_analysis.is_some() {
                        if has_status {
                            ui.separator();
                        }
                        ui.label(tr(
                            ui,
                            "Analyzing navigation data…",
                            "Анализ навигационных данных…",
                        ));
                        has_status = true;
                    }
                    if app.map_stale && app.map_download.is_none() {
                        if ui.button(tr(ui, "Update map", "Обновить карту")).clicked()
                        {
                            app.download_offline_map(true, false);
                        }
                        ui.colored_label(
                            egui::Color32::GOLD,
                            tr(
                                ui,
                                "Offline map is over 6 months old",
                                "Офлайн-карта старше 6 месяцев",
                            ),
                        );
                        has_status = true;
                    }
                    if app.map_download.is_some() {
                        if has_status {
                            ui.separator();
                        }
                        if let Some(progress) = app.map_progress {
                            ui.add(
                                egui::ProgressBar::new(progress)
                                    .desired_width(100.0)
                                    .show_percentage(),
                            );
                        } else {
                            ui.label(tr(ui, "Downloading…", "Загрузка…"));
                        }
                        // Right-to-left layout: added last, shown to the left of the bar.
                        ui.label(tr(ui, "Downloading offline map:", "Загрузка офлайн-карты:"));
                    }
                });
            });
        });
}

fn update_map_theme(app: &mut MyApp, ctx: &egui::Context) {
    let dark = ctx.global_style().visuals.dark_mode;
    let changed = ctx.data_mut(|data| {
        let id = egui::Id::new("map_theme");
        let previous = data.get_temp::<bool>(id);
        data.insert_temp(id, dark);
        previous.is_some_and(|previous| previous != dark)
    });
    if changed {
        dispose_map_tiles(&mut app.map_tiles);
    }
}

fn disable_static_text_selection(root_ui: &mut egui::Ui) {
    root_ui
        .ctx()
        .global_style_mut(|style| style.interaction.selectable_labels = false);
    root_ui.reset_style();
}

pub(crate) fn dispose_map_tiles(tiles: &mut Option<walkers::HttpTiles>) {
    if let Some(tiles) = tiles.take() {
        drop_on_background_thread(tiles);
    }
}

fn drop_on_background_thread<T: Send + 'static>(value: T) {
    std::thread::spawn(move || drop(value));
}

#[cfg(test)]
mod tests {
    use super::fonts::run_test_ui;
    use super::{disable_static_text_selection, egui, show_status_bar};
    use crate::{
        MyApp,
        app::Language,
        simulator::{SimOutputType, SimState},
    };

    #[test]
    fn undersized_restored_window_is_repaired_without_changing_normal_sizes() {
        let monitor = egui::vec2(1920.0, 1080.0);
        assert_eq!(
            super::corrected_window_size(egui::vec2(64.0, 64.0), monitor),
            Some(egui::vec2(800.0, 600.0))
        );
        assert_eq!(
            super::corrected_window_size(egui::vec2(1000.0, 500.0), monitor),
            Some(egui::vec2(1000.0, 600.0))
        );
        assert_eq!(
            super::corrected_window_size(egui::vec2(1100.0, 750.0), monitor),
            None
        );
        assert_eq!(
            super::corrected_window_size(egui::vec2(640.0, 480.0), egui::vec2(640.0, 480.0)),
            None
        );
    }

    #[test]
    fn static_labels_do_not_support_text_selection() {
        let context = super::fonts::test_context();
        let mut label_sense = None;
        let _output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            disable_static_text_selection(root_ui);
            egui::CentralPanel::default().show(root_ui, |ui| {
                label_sense = Some(ui.label("Static text").sense);
            });
        });

        let sense = label_sense.expect("label should render");
        assert!(!sense.senses_drag());
    }

    #[test]
    fn background_disposal_does_not_block_the_caller() -> Result<(), Box<dyn std::error::Error>> {
        struct BlockingDrop(std::sync::mpsc::Receiver<()>);
        impl Drop for BlockingDrop {
            fn drop(&mut self) {
                self.0.recv().expect("release blocking drop");
            }
        }

        let (release_tx, release_rx) = std::sync::mpsc::channel();
        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let thread = std::thread::spawn(move || {
            super::drop_on_background_thread(BlockingDrop(release_rx));
            done_tx.send(()).expect("signal disposal");
        });
        let finished = done_rx.recv_timeout(std::time::Duration::from_secs(2));
        release_tx.send(())?;
        thread.join().map_err(|_panic| "disposal thread panicked")?;
        finished?;
        Ok(())
    }

    #[test]
    fn status_bar_handles_a_zero_width_startup_frame() {
        let context = super::fonts::test_context();
        let mut app = MyApp::default();
        let _output = run_test_ui(
            &context,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(0.0, 750.0),
                )),
                ..egui::RawInput::default()
            },
            |ui| show_status_bar(&mut app, ui),
        );
    }

    #[test]
    fn status_bar_does_not_show_a_fallback_message() {
        let context = super::fonts::test_context();
        crate::ui::language::set_language(&context, Language::English);
        let mut app = MyApp::default();
        let output = run_test_ui(
            &context,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                ..egui::RawInput::default()
            },
            |ui| {
                show_status_bar(&mut app, ui);
            },
        );

        assert!(output.shapes.iter().all(|shape| match &shape.shape {
            egui::Shape::Text(text) => text.galley.text() != "Ready",
            _ => true,
        }));
    }

    #[test]
    fn status_bar_translates_error_prefixes_when_the_language_changes() {
        let context = super::fonts::test_context();
        let mut app = MyApp {
            map_error: Some(crate::app::UiError::new("download failed", "сбой загрузки")),
            draw_route_status: Some(crate::app::UiError::new("invalid file", "неверный файл")),
            status: super::AppStatus::Error(crate::app::UiError::new(
                "missing name",
                "нет названия",
            )),
            ..MyApp::default()
        };
        for (language, expected) in [
            (
                Language::English,
                [
                    "Map: download failed",
                    "Route import: invalid file",
                    "Route: missing name",
                ],
            ),
            (
                Language::Russian,
                [
                    "Карта: сбой загрузки",
                    "Импорт маршрута: неверный файл",
                    "Маршрут: нет названия",
                ],
            ),
        ] {
            crate::ui::language::set_language(&context, language);
            let output = run_test_ui(&context, egui::RawInput::default(), |ui| {
                show_status_bar(&mut app, ui);
            });
            for label in expected {
                assert!(output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label)
                }), "missing status label: {label}");
            }
        }
    }

    #[test]
    fn every_detailed_output_status_is_white_and_left_aligned_during_static_mode() {
        let context = super::fonts::test_context();
        crate::ui::language::set_language(&context, Language::English);
        let mut app = MyApp {
            sim_output_type: SimOutputType::HackRf,
            sim_iq_file_path: std::path::Path::new("captures")
                .join("static.iq")
                .display()
                .to_string(),
            sim_portapack_c8_path: std::path::Path::new("captures")
                .join("static.C8")
                .display()
                .to_string(),
            sim_udp_addr: "127.0.0.1:4567".to_owned(),
            sim_tcp_port: 4321,
            sim_static_thread: Some(std::thread::spawn(|| {})),
            sim_static_state: std::sync::Arc::new(std::sync::Mutex::new(SimState {
                bytes_sent: 12_345_678,
                ..SimState::default()
            })),
            ..MyApp::default()
        };

        for (output_type, expected, sample_rate) in [
            (
                SimOutputType::HackRf,
                "HackRF selected — status unknown · 1575.42 MHz · TX 47 dB · amp off",
                "3.00 MS/s",
            ),
            (
                SimOutputType::IqFile,
                "File output · IQ · static.iq",
                "3.00 MS/s",
            ),
            (
                SimOutputType::PortaPackC8,
                "File output · PortaPack C8 · static.C8",
                "3.00 MS/s",
            ),
            (
                SimOutputType::Udp,
                "Output: UDP · 127.0.0.1:4567",
                "3.00 MS/s",
            ),
            (
                SimOutputType::Tcp,
                "Output: TCP server · port 4321",
                "3.00 MS/s",
            ),
            (
                SimOutputType::Null,
                "Output: Null · samples discarded",
                "3.00 MS/s",
            ),
        ] {
            app.sim_output_type = output_type;
            let output = run_test_ui(
                &context,
                egui::RawInput {
                    screen_rect: Some(egui::Rect::from_min_size(
                        egui::Pos2::ZERO,
                        egui::vec2(1200.0, 800.0),
                    )),
                    ..egui::RawInput::default()
                },
                |ui| {
                    show_status_bar(&mut app, ui);
                },
            );
            let output_status = output.shapes.iter().find_map(|shape| match &shape.shape {
                egui::Shape::Text(text) if text.galley.text().starts_with(expected) => Some(text),
                _ => None,
            });
            let Some(output_status) = output_status else {
                panic!("missing output status: {expected}");
            };
            assert!(output_status.pos.x < 600.0);
            assert!(
                output_status
                    .galley
                    .text()
                    .contains(&format!("{sample_rate} · 12.35 MB output"))
            );
            assert!(
                output_status
                    .galley
                    .job
                    .sections
                    .iter()
                    .all(|section| section.format.color == egui::Color32::WHITE)
            );
        }
    }
}
