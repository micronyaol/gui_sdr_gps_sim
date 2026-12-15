//! Application chrome: navigation sidebar and the central-panel dispatcher that
//! routes to the active page.

use eframe::egui;

use crate::app::{AppPage, Language, MyApp};
use crate::ui::language::{set_language, tr};
use crate::ui::library::show_routes_page;
use crate::ui::route::show_create_route_page;
use crate::ui::sim::{show_sdr_gps_header, show_sdr_gps_page};
use crate::ui::waypoints::show_waypoints_page;
use crate::ui::widgets::app_window;
use crate::waypoint::WaypointEntry;

pub(crate) fn show_nav_panel(app: &mut MyApp, root_ui: &mut egui::Ui) {
    let language = app.language;
    egui::Panel::left("nav_panel")
        .exact_size(44.0)
        .resizable(false)
        .show(root_ui, |ui| {
            if nav_button(
                ui,
                AppPage::SdrGpsSimulator,
                app.current_mode == AppPage::SdrGpsSimulator,
                language.text(
                    "GPS Simulator — transmit GPS L1 C/A signals via HackRF \
                 from a dynamic route or a static position.",
                    "Симулятор GPS — передача сигналов GPS L1 C/A через HackRF \
                 по маршруту или из неподвижной точки.",
                ),
            ) {
                navigate(app, AppPage::SdrGpsSimulator);
            }
            if nav_button(
                ui,
                AppPage::CreateUmfRoute,
                app.current_mode == AppPage::CreateUmfRoute,
                language.text(
                    "Create Route — generate a route CSV from BRouter, a line drawn on the map, \
                 or a GeoJSON, GPX, or KML file.",
                    "Создание маршрута — сохраните маршрут в CSV: получите его из BRouter, \
                 нарисуйте на карте или импортируйте из файла GeoJSON, GPX или KML.",
                ),
            ) {
                navigate(app, AppPage::CreateUmfRoute);
            }
            if nav_button(
                ui,
                AppPage::ManageWaypoints,
                app.current_mode == AppPage::ManageWaypoints,
                language.text(
                    "Manage Waypoints — store and organise named geographic coordinates \
                 to use as route endpoints or static simulation positions.",
                    "Путевые точки — сохраняйте и упорядочивайте именованные координаты, \
                 чтобы использовать их как начальные и конечные точки маршрутов \
                 или как положение приёмника в статическом режиме.",
                ),
            ) {
                navigate(app, AppPage::ManageWaypoints);
            }
            if nav_button(
                ui,
                AppPage::ManageUmfRoutes,
                app.current_mode == AppPage::ManageUmfRoutes,
                language.text(
                    "Route Library — view saved routes on the map, edit them, or delete them.",
                    "Библиотека маршрутов — просматривайте сохранённые маршруты на карте, \
                 редактируйте и удаляйте их.",
                ),
            ) {
                navigate(app, AppPage::ManageUmfRoutes);
            }
            ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                show_info_button(ui);
                let response = ui
                    .add_sized([ui.available_width(), 36.0], egui::Button::new(""))
                    .on_hover_text(tr(ui, "Theme", "Тема"));
                let center = response.rect.center();
                let stroke = egui::Stroke::new(1.7, ui.visuals().widgets.inactive.fg_stroke.color);
                let painter = ui.painter();
                painter.circle_stroke(center, 4.5, stroke);
                for angle in [
                    0.0_f32,
                    std::f32::consts::FRAC_PI_4,
                    std::f32::consts::FRAC_PI_2,
                    3.0 * std::f32::consts::FRAC_PI_4,
                ] {
                    let direction = egui::vec2(angle.cos(), angle.sin());
                    painter
                        .line_segment([center + direction * 7.0, center + direction * 9.0], stroke);
                    painter
                        .line_segment([center - direction * 7.0, center - direction * 9.0], stroke);
                }
                egui::Popup::menu(&response).show(|ui| {
                    for (preference, label) in [
                        (egui::ThemePreference::System, tr(ui, "System", "Системная")),
                        (egui::ThemePreference::Dark, tr(ui, "Dark", "Тёмная")),
                        (egui::ThemePreference::Light, tr(ui, "Light", "Светлая")),
                    ] {
                        ui.selectable_value(&mut app.theme_preference, preference, label);
                    }
                });
                show_language_menu(app, ui);
            });
        });
    show_about_window(root_ui.ctx(), language);
}

fn show_info_button(ui: &mut egui::Ui) -> egui::Response {
    let margin = egui::Frame::side_top_panel(ui.style()).inner_margin;
    ui.add_space(f32::from(margin.left - margin.bottom).max(0.0));
    let label = tr(ui, "About", "О программе");
    let response = ui
        .add_sized([ui.available_width(), 36.0], egui::Button::new(""))
        .on_hover_text(label);
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    let center = response.rect.center();
    let stroke = egui::Stroke::new(1.7, ui.visuals().widgets.inactive.fg_stroke.color);
    ui.painter().circle_stroke(center, 8.0, stroke);
    ui.painter()
        .circle_filled(center + egui::vec2(0.0, -4.0), 1.0, stroke.color);
    ui.painter().line_segment(
        [
            center + egui::vec2(0.0, -1.0),
            center + egui::vec2(0.0, 4.0),
        ],
        stroke,
    );
    if response.clicked() {
        ui.ctx()
            .data_mut(|data| data.insert_temp(egui::Id::new("about_open"), true));
    }
    response
}

fn show_about_window(ctx: &egui::Context, language: Language) {
    let id = egui::Id::new("about_open");
    let mut open = ctx.data(|data| data.get_temp::<bool>(id).unwrap_or_default());
    if open {
        app_window(language.text("About", "О программе"))
            .id(egui::Id::new("about_window"))
            .open(&mut open)
            .resizable(false)
            .show(ctx, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add(
                        egui::Image::new(egui::include_image!("../../assets/img/icon-256.png"))
                            .fit_to_exact_size(egui::vec2(80.0, 80.0)),
                    );
                    ui.heading("GUI SDR GPS Simulator");
                    ui.label(format!(
                        "{} {}",
                        language.text("Version", "Версия"),
                        env!("CARGO_PKG_VERSION")
                    ));
                    ui.hyperlink_to("GitHub", "https://github.com/micronyaol/gui_sdr_gps_sim");
                    ui.hyperlink_to(
                        language.text("License: GPL-3.0-or-later", "Лицензия: GPL-3.0-or-later"),
                        "https://github.com/micronyaol/gui_sdr_gps_sim/blob/main/LICENSE",
                    );
                    ui.hyperlink_to(
                        language.text("Release notes", "История выпусков"),
                        "https://github.com/micronyaol/gui_sdr_gps_sim/releases",
                    );
                    ui.hyperlink_to(
                        language.text("Report an issue", "Сообщить о проблеме"),
                        "https://github.com/micronyaol/gui_sdr_gps_sim/issues",
                    );
                });
            });
        ctx.data_mut(|data| data.insert_temp(id, open));
    }
}

fn show_language_menu(app: &mut MyApp, ui: &mut egui::Ui) {
    let label = tr(ui, "Language", "Язык");
    let response = ui.add_sized(
        [ui.available_width(), 36.0],
        egui::Button::new(app.language.text("EN", "RU")),
    );
    response.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
    egui::Popup::menu(&response.on_hover_text(label)).show(|ui| {
        let previous = app.language;
        ui.selectable_value(&mut app.language, Language::English, "English");
        ui.selectable_value(&mut app.language, Language::Russian, "Русский");
        if previous != app.language {
            set_language(ui.ctx(), app.language);
            ui.ctx().request_repaint();
        }
    });
}

/// Switches to a new page, auto-saving waypoints if leaving [`AppPage::ManageWaypoints`],
/// and loading them when entering it.
pub(crate) fn navigate(app: &mut MyApp, new_page: AppPage) {
    if app.current_mode == AppPage::ManageWaypoints && new_page != AppPage::ManageWaypoints {
        app.save_waypoints();
    }
    if new_page == AppPage::ManageWaypoints {
        app.load_waypoints();
    }
    if new_page == AppPage::ManageUmfRoutes {
        app.clear_and_rescan_library();
        // Restore the map preview for the previously selected row (if still valid).
        if let Some(i) = app.library_selected_row {
            if let Some(entry) = app.library.get(i) {
                let name = entry.name.clone();
                app.load_library_route(&name);
            } else {
                // Selected index no longer exists after rescan — clear stale state.
                app.library_selected_row = None;
                app.lib_route_points.clear();
            }
        }
    }
    app.current_mode = new_page;
}

fn nav_button(ui: &mut egui::Ui, page: AppPage, active: bool, tooltip: &str) -> bool {
    let response = ui.add_sized(
        [ui.available_width(), 36.0],
        egui::Button::new("").selected(active),
    );
    response.widget_info(|| {
        egui::WidgetInfo::selected(egui::WidgetType::Button, ui.is_enabled(), active, tooltip)
    });

    let center = response.rect.center();
    let point = |x: f32, y: f32| center + egui::vec2(x, y);
    let painter = ui.painter();
    let stroke = egui::Stroke::new(1.7, ui.visuals().widgets.inactive.fg_stroke.color);
    let line = |points: &[(f32, f32)]| {
        painter.add(egui::Shape::line(
            points.iter().map(|&(x, y)| point(x, y)).collect(),
            stroke,
        ));
    };

    match page {
        AppPage::SdrGpsSimulator => {
            line(&[(0.0, 8.0), (0.0, -2.0)]);
            painter.circle_stroke(point(0.0, -4.0), 2.0, stroke);
            line(&[(-5.0, 0.0), (-7.0, -4.0), (-5.0, -8.0)]);
            line(&[(5.0, 0.0), (7.0, -4.0), (5.0, -8.0)]);
            line(&[(-5.0, 8.0), (5.0, 8.0)]);
        }
        AppPage::CreateUmfRoute => {
            painter.circle_stroke(point(-7.0, 6.0), 2.0, stroke);
            painter.circle_stroke(point(7.0, -6.0), 2.0, stroke);
            line(&[(-5.0, 6.0), (1.0, 6.0), (1.0, -6.0), (5.0, -6.0)]);
        }
        AppPage::ManageWaypoints => {
            line(&[
                (-6.0, -2.0),
                (-6.0, -6.0),
                (-3.0, -9.0),
                (3.0, -9.0),
                (6.0, -6.0),
                (6.0, -2.0),
                (0.0, 8.0),
                (-6.0, -2.0),
            ]);
            painter.circle_stroke(point(0.0, -4.0), 2.0, stroke);
        }
        AppPage::ManageUmfRoutes => {
            line(&[
                (-8.0, -7.0),
                (8.0, -7.0),
                (8.0, 8.0),
                (-8.0, 8.0),
                (-8.0, -7.0),
            ]);
            for y in [-3.0, 1.0, 5.0] {
                line(&[(-4.0, y), (4.0, y)]);
            }
        }
    }

    response.on_hover_text(tooltip).clicked()
}

#[expect(
    clippy::too_many_lines,
    reason = "central panel dispatches to all pages and applies deferred actions for each — splitting further would obscure the control flow"
)]
pub(crate) fn show_central_panel(app: &mut MyApp, root_ui: &mut egui::Ui) {
    // Copy current_mode (it's Copy) before entering the closure so we can
    // still borrow `app` mutably inside it.
    let current_mode = app.current_mode;

    let ctx = root_ui.ctx().clone();
    egui::CentralPanel::default().show(root_ui, |ui| {
        if current_mode == AppPage::SdrGpsSimulator {
            show_sdr_gps_header(app, ui);
        }

        egui::ScrollArea::vertical()
            .id_salt(format!("page_scroll_{current_mode:?}"))
            .auto_shrink([false; 2])
            .show(ui, |ui| {
                match current_mode {
                    AppPage::SdrGpsSimulator => show_sdr_gps_page(app, ui, &ctx),
                    AppPage::CreateUmfRoute => {
                        // Collect deferred mutations to apply after the UI is rendered,
                        // avoiding conflicts with borrows held inside the egui closures.
                        let actions = show_create_route_page(app, ui);
                        if let Some(i) = actions.to_remove {
                            app.viapoints.remove(i);
                        }
                        if actions.add_via {
                            app.viapoints.push(WaypointEntry::default());
                        }
                        if actions.do_generate {
                            app.generate();
                        }
                        if let Some(pos) = actions.set_start {
                            app.start.text = pos;
                        }
                        if let Some(pos) = actions.set_end {
                            app.end.text = pos;
                        }
                        if let Some(pos) = actions.add_via_with_pos {
                            app.viapoints.push(WaypointEntry { text: pos });
                        }
                        if actions.open_geojson_dialog {
                            app.route_geojson_dialog = Some(crate::simulator::open_file_dialog(
                                tr(
                                    ui,
                                    "Select GeoJSON Route File",
                                    "Выберите файл маршрута GeoJSON",
                                ),
                                &[("GeoJSON", &["geojson", "json"])],
                                crate::paths::route_dir().ok(),
                            ));
                        }
                        if actions.draw_undo_last {
                            app.draw_route_points.pop();
                        }
                        if actions.draw_clear {
                            app.draw_route_points.clear();
                            app.draw_route_status = None;
                        }
                        if actions.draw_open_import_dialog {
                            app.draw_import_dialog = Some(crate::simulator::open_file_dialog(
                                tr(
                                    ui,
                                    "Import GPX or KML Route File",
                                    "Импорт маршрута из GPX или KML",
                                ),
                                &[(tr(ui, "Route files", "Файлы маршрутов"), &["gpx", "kml"])],
                                None,
                            ));
                        }
                    }
                    AppPage::ManageWaypoints => {
                        let actions = show_waypoints_page(app, ui);
                        if let Some(i) = actions.edit_index {
                            app.wp_selected_row = Some(i);
                            if let Some(wp) = app.waypoints.get(i) {
                                app.wp_map_memory
                                    .center_at(walkers::lat_lon(wp.lat, wp.lon));
                            }
                            app.edit_waypoint(i);
                        }
                        if let Some(i) = actions.delete_index {
                            if app.wp_selected_row == Some(i) {
                                app.wp_selected_row = None;
                            }
                            app.delete_waypoint(i);
                        }
                        if let Some(i) = actions.select_index {
                            app.wp_selected_row = Some(i);
                            if let Some(wp) = app.waypoints.get(i) {
                                app.wp_map_memory
                                    .center_at(walkers::lat_lon(wp.lat, wp.lon));
                            }
                        }
                        if actions.save {
                            app.save_waypoints();
                        }
                    }
                    AppPage::ManageUmfRoutes => {
                        let actions = show_routes_page(app, ui);
                        if let Some(i) = actions.select_row {
                            app.library_selected_row = Some(i);
                            if let Some(entry) = app.library.get(i) {
                                let name = entry.name.clone();
                                app.load_library_route(&name);
                            }
                        }
                        if let Some(i) = actions.delete_row
                            && app.delete_library_route(i)
                        {
                            app.clear_and_rescan_library();
                            // Clear selection/map if the deleted row was selected.
                            if app.library_selected_row == Some(i) {
                                app.library_selected_row = None;
                                app.lib_route_points.clear();
                            }
                        }
                        if let Some(i) = actions.edit_row {
                            app.load_lib_edit_route(i);
                        }
                        if actions.done_editing {
                            app.lib_edit_entry_idx = None;
                        }
                        if actions.open_in_draw {
                            app.open_lib_edit_in_draw_route();
                            app.current_mode = AppPage::CreateUmfRoute;
                        }
                    }
                }
            }); // ScrollArea
    });
}

#[cfg(test)]
mod tests {
    use super::{Language, egui, show_about_window, show_info_button};
    use crate::ui::fonts::run_test_ui;

    #[test]
    fn info_button_has_equal_sidebar_and_bottom_margins() {
        let ctx = crate::ui::fonts::test_context();
        let _output = run_test_ui(&ctx, egui::RawInput::default(), |root_ui| {
            let panel = egui::Panel::left("test_nav")
                .exact_size(44.0)
                .show(root_ui, |ui| {
                    ui.with_layout(egui::Layout::bottom_up(egui::Align::Center), |ui| {
                        show_info_button(ui).rect
                    })
                    .inner
                });
            let left = panel.inner.left() - panel.response.rect.left();
            let bottom = panel.response.rect.bottom() - panel.inner.bottom();
            assert!((left - bottom).abs() < 0.01);
        });
    }

    #[test]
    fn about_window_shows_localized_version_only_when_open() {
        let ctx = crate::ui::fonts::test_context();
        let id = egui::Id::new("about_open");
        for (open, language, label) in [
            (false, Language::English, "Version"),
            (true, Language::English, "Version"),
            (true, Language::Russian, "Версия"),
        ] {
            ctx.data_mut(|data| data.insert_temp(id, open));
            let _output = run_test_ui(&ctx, egui::RawInput::default(), |ui| {
                show_about_window(ui.ctx(), language);
            });
            let output = run_test_ui(&ctx, egui::RawInput::default(), |ui| {
                show_about_window(ui.ctx(), language);
            });
            let version = format!("{label} {}", env!("CARGO_PKG_VERSION"));
            let shown = output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == version)
            });
            assert_eq!(shown, open);
            for label in [
                language.text("License: GPL-3.0-or-later", "Лицензия: GPL-3.0-or-later"),
                language.text("Release notes", "История выпусков"),
                language.text("Report an issue", "Сообщить о проблеме"),
            ] {
                let shown = output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == label)
                });
                assert_eq!(shown, open);
            }
        }
    }

    #[test]
    fn about_window_loads_its_embedded_icon() {
        let ctx = crate::ui::fonts::test_context();
        egui_extras::install_image_loaders(&ctx);
        ctx.data_mut(|data| data.insert_temp(egui::Id::new("about_open"), true));

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                show_about_window(ui.ctx(), Language::English);
            });
            let loaded = output.textures_delta.set.iter().any(|(id, deltas)| {
                *id != egui::TextureId::default()
                    && deltas.iter().any(|delta| delta.image.size() == [256, 256])
            });
            output.textures_delta.clear();
            if loaded {
                break;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "About icon did not load"
            );
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
    }

    #[test]
    fn about_window_does_not_collapse_from_title_bar_button() {
        let ctx = crate::ui::fonts::test_context();
        let open_id = egui::Id::new("about_open");
        ctx.data_mut(|data| data.insert_temp(open_id, true));

        let input = |events| egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            events,
            ..Default::default()
        };
        let render = |events| {
            run_test_ui(&ctx, input(events), |ui| {
                show_about_window(ui.ctx(), Language::English);
            })
        };

        drop(render(Vec::new()));
        drop(render(Vec::new()));

        let rect = egui::AreaState::load(&ctx, egui::Id::new("about_window"))
            .expect("About window area should exist")
            .rect();
        let button_pos = egui::pos2(rect.left() + 20.0, rect.top() + 25.0);
        drop(render(vec![
            egui::Event::PointerMoved(button_pos),
            egui::Event::PointerButton {
                pos: button_pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            },
        ]));
        let output = render(vec![egui::Event::PointerButton {
            pos: button_pos,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        }]);

        let version = format!("Version {}", env!("CARGO_PKG_VERSION"));
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == version)
        }));
    }
}
