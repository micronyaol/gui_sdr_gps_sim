//! Create UMF Route page - `BRouter` directions, `GeoJSON` import, and the
//! draw-a-route map editor.

use eframe::egui;
use walkers::{HttpTiles, Map, lat_lon};

use crate::app::{AppStatus, Language, MyApp, RouteSource};
use crate::map_plugin::{ClickCapturePlugin, PolylinePlugin, WaypointMarkerPlugin};
use crate::ui::language::{language, point_count, tr, tr_format};
use crate::ui::widgets::{add_map_zoom_controls, map_split, page_heading};

/// Available `BRouter` routing profiles and their display labels.
const BROUTER_PROFILES: &[(&str, &str, &str)] = &[
    ("trekking", "Walking / hiking", "Пешком / поход"),
    ("fastbike", "Cycling", "На велосипеде"),
    (
        "fastbike-lowtraffic",
        "Cycling – low traffic",
        "На велосипеде — меньше трафика",
    ),
    ("car-fast", "Driving – fastest", "На машине — быстрее"),
    ("car-eco", "Driving – economical", "На машине — экономнее"),
];

/// Returns the display label for a given `BRouter` profile id, or the raw id if
/// not found.
fn brouter_profile_label(profile: &str, language: Language) -> &str {
    BROUTER_PROFILES
        .iter()
        .find(|(id, _, _)| *id == profile)
        .map_or(profile, |&(_, english, russian)| {
            language.text(english, russian)
        })
}

/// Deferred mutations requested by the route-creator page UI.
#[derive(Default)]
pub(crate) struct RoutePageActions {
    pub(crate) do_generate: bool,
    pub(crate) to_remove: Option<usize>,
    pub(crate) add_via: bool,
    pub(crate) set_start: Option<String>,
    pub(crate) set_end: Option<String>,
    pub(crate) add_via_with_pos: Option<String>,
    pub(crate) open_geojson_dialog: bool,
    /// Draw/import tab: remove the last polyline vertex.
    pub(crate) draw_undo_last: bool,
    /// Draw/import tab: remove all polyline vertices.
    pub(crate) draw_clear: bool,
    /// Draw/import tab: open a `GPX`/`KML` import file dialog.
    pub(crate) draw_open_import_dialog: bool,
}

/// Lazily initialises the HTTP tile fetcher the first time the map is shown.
pub(crate) fn ensure_map_tiles(app: &mut MyApp, ctx: &egui::Context) {
    if app.map_tiles.is_none() {
        app.map_tiles = Some(crate::ui::widgets::new_map_tiles(ctx));
    }
}

/// Renders the OSM map widget with waypoint markers and click capture.
pub(crate) fn show_map_widget(
    map_tiles: &mut Option<HttpTiles>,
    map_memory: &mut walkers::MapMemory,
    map_clicked: &mut Option<crate::map_plugin::ClickResult>,
    markers: &[(walkers::Position, egui::Color32)],
    ui: &mut egui::Ui,
) {
    let center = lat_lon(52.37308687621991, 4.893432625781817); // Amsterdam

    let map = Map::new(
        map_tiles.as_mut().map(|t| t as &mut dyn walkers::Tiles),
        map_memory,
        center,
    )
    .zoom_gesture(true)
    .zoom_with_ctrl(false)
    .panning(false)
    .with_plugin(WaypointMarkerPlugin { markers })
    .with_plugin(ClickCapturePlugin { out: map_clicked });

    let map_response = ui.add_sized(ui.available_size(), map);
    add_map_zoom_controls(ui, map_response.rect, "route_map_zoom", map_memory);
}

/// Shows a popup anchored to the click position with coordinate assignment buttons.
/// Returns `true` when the popup should be dismissed.
pub(crate) fn show_map_click_popup(
    ui: &egui::Ui,
    click: &crate::map_plugin::ClickResult,
    actions: &mut RoutePageActions,
) -> bool {
    let lat = click.position.y();
    let lon = click.position.x();
    let coord = format!("{lat:.6}, {lon:.6}");
    let mut dismissed = false;

    egui::Area::new(egui::Id::new("map_click_popup"))
        .fixed_pos(click.screen_pos + egui::vec2(8.0, 8.0))
        .order(egui::Order::Foreground)
        .show(ui.ctx(), |ui| {
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.label(coord.clone()).on_hover_text(tr(
                    ui,
                    "Coordinates of the map click in decimal degrees.",
                    "Координаты выбранной точки в десятичных градусах.",
                ));
                ui.separator();
                if ui
                    .button(tr(ui, "Set as Start", "Сделать началом"))
                    .on_hover_text(tr(
                        ui,
                        "Use this position as the route start point.",
                        "Начать маршрут в этой точке.",
                    ))
                    .clicked()
                {
                    actions.set_start = Some(coord.clone());
                    dismissed = true;
                }
                if ui
                    .button(tr(ui, "Add as Via Point", "Добавить промежуточную точку"))
                    .on_hover_text(tr(
                        ui,
                        "Add this position as an intermediate via point.",
                        "Добавить эту точку между началом и концом маршрута.",
                    ))
                    .clicked()
                {
                    actions.add_via_with_pos = Some(coord.clone());
                    dismissed = true;
                }
                if ui
                    .button(tr(ui, "Set as End", "Сделать концом"))
                    .on_hover_text(tr(
                        ui,
                        "Use this position as the route end point.",
                        "Закончить маршрут в этой точке.",
                    ))
                    .clicked()
                {
                    actions.set_end = Some(coord.clone());
                    dismissed = true;
                }
                ui.separator();
                if ui
                    .button(tr(ui, "Dismiss", "Закрыть"))
                    .on_hover_text(tr(ui, "Close this popup.", "Закрыть всплывающее окно."))
                    .clicked()
                {
                    dismissed = true;
                }
            });
        });

    dismissed
}

/// Lazily initialises the HTTP tile fetcher for the draw-route map.
pub(crate) fn ensure_draw_map_tiles(app: &mut MyApp, ctx: &egui::Context) {
    if app.draw_map_tiles.is_none() {
        app.draw_map_tiles = Some(crate::ui::widgets::new_map_tiles(ctx));
    }
}

/// Renders the draw-route OSM map with the polyline overlay and click capture.
pub(crate) fn show_draw_map_widget(
    map_tiles: &mut Option<HttpTiles>,
    map_memory: &mut walkers::MapMemory,
    map_clicked: &mut Option<crate::map_plugin::ClickResult>,
    points: &[walkers::Position],
    ui: &mut egui::Ui,
) {
    let center = lat_lon(52.37308687621991, 4.893432625781817);
    let map = Map::new(
        map_tiles.as_mut().map(|t| t as &mut dyn walkers::Tiles),
        map_memory,
        center,
    )
    .zoom_gesture(true)
    .zoom_with_ctrl(false)
    .panning(false)
    .with_plugin(ClickCapturePlugin { out: map_clicked })
    .with_plugin(PolylinePlugin { points });

    let map_response = ui.add_sized(ui.available_size(), map);
    add_map_zoom_controls(ui, map_response.rect, "draw_map_zoom", map_memory);
}

pub(crate) fn show_create_route_page(app: &mut MyApp, ui: &mut egui::Ui) -> RoutePageActions {
    let mut actions = RoutePageActions::default();
    let title = tr(ui, "UMF Route Creator", "Создание маршрута UMF");
    page_heading(ui, title);
    map_split(
        ui,
        "route_creator_split",
        &mut (app, &mut actions),
        |state, ui| show_route_map(state.0, ui, state.1),
        |state, ui| show_route_controls(state.0, ui, state.1),
    );
    actions
}

fn show_route_map(app: &mut MyApp, ui: &mut egui::Ui, actions: &mut RoutePageActions) {
    match app.route_source {
        RouteSource::Brouter => {
            // ── Map widget ────────────────────────────────────────────────────
            // Build markers from the current text fields before taking mutable
            // borrows on map_tiles / map_memory.
            // Start = green, via = orange, end = red.
            let mut markers: Vec<(walkers::Position, egui::Color32)> = Vec::new();
            if let Ok(c) = crate::geo::parse_coords(&app.start.text) {
                if let [lat, lon, ..] = c.as_slice() {
                    markers.push((lat_lon(*lat, *lon), egui::Color32::from_rgb(50, 200, 50)));
                }
            }
            for via in &app.viapoints {
                if let Ok(c) = crate::geo::parse_coords(&via.text) {
                    if let [lat, lon, ..] = c.as_slice() {
                        markers.push((lat_lon(*lat, *lon), egui::Color32::from_rgb(255, 140, 0)));
                    }
                }
            }
            if let Ok(c) = crate::geo::parse_coords(&app.end.text) {
                if let [lat, lon, ..] = c.as_slice() {
                    markers.push((lat_lon(*lat, *lon), egui::Color32::from_rgb(220, 50, 50)));
                }
            }
            if let Some(click) = &app.map_clicked {
                markers.push((click.position, egui::Color32::from_rgb(70, 150, 255)));
            }

            ensure_map_tiles(app, ui.ctx());
            show_map_widget(
                &mut app.map_tiles,
                &mut app.map_memory,
                &mut app.map_clicked,
                &markers,
                ui,
            );
            if app.map_clicked.is_some() {
                if let Some(click) = app.map_clicked.take() {
                    let dismissed = show_map_click_popup(ui, &click, actions);
                    if !dismissed {
                        app.map_clicked = Some(click);
                    }
                }
            }
        }
        RouteSource::DrawImport => {
            ensure_draw_map_tiles(app, ui.ctx());

            // Clone points so we can borrow map tile/memory fields separately.
            let points: Vec<walkers::Position> = app.draw_route_points.clone();

            show_draw_map_widget(
                &mut app.draw_map_tiles,
                &mut app.draw_map_memory,
                &mut app.draw_map_clicked,
                &points,
                ui,
            );

            // Appending a clicked position is safe here: the map widget's mutable
            // borrows have already been released.
            if let Some(click) = app.draw_map_clicked.take() {
                app.draw_route_points.push(click.position);
                app.draw_route_status = None;
            }
        }
        RouteSource::GeoJsonFile | RouteSource::ImportKmlGpx => {
            ui.label(tr(
                ui,
                "Select BRouter or Draw route to use the map.",
                "Для работы с картой выберите BRouter или «Нарисовать маршрут».",
            ));
        }
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "route controls cover four source modes"
)]
fn show_route_controls(app: &mut MyApp, ui: &mut egui::Ui, actions: &mut RoutePageActions) {
    ui.horizontal(|ui| {
        ui.label(tr(ui, "Route name:", "Название маршрута:"))
            .on_hover_text(tr(
                ui,
                "Name used for the output files: {name}.csv and {name}.geojson.",
                "Название используется в именах выходных файлов: {name}.csv и {name}.geojson.",
            ));
        ui.text_edit_singleline(&mut app.route_name)
            .on_hover_text(tr(
                ui,
                "Enter a filename-safe name for the route (no spaces or special characters).",
                "Введите название маршрута без пробелов и специальных символов.",
            ));
    });

    ui.add_space(4.0);

    // ── Route source selector ─────────────────────────────────────────────────
    ui.horizontal_wrapped(|ui| {
        ui.label(tr(ui, "Route source:", "Источник маршрута:"))
            .on_hover_text(tr(ui, "Choose how the route geometry is obtained.", "Выберите способ построения маршрута."));
        ui.selectable_value(&mut app.route_source, RouteSource::Brouter, "BRouter")
            .on_hover_text(tr(ui,
                "Fetch a route from the public BRouter service. Internet required; no API key.",
                "Получить маршрут из открытого сервиса BRouter. Нужен интернет, ключ API не требуется.",
            ));
        ui.selectable_value(
            &mut app.route_source,
            RouteSource::GeoJsonFile,
            tr(ui, "Load GeoJSON file", "Загрузить GeoJSON"),
        )
        .on_hover_text(tr(ui, "Load a pre-existing GeoJSON route file from disk.", "Загрузить готовый маршрут из файла GeoJSON."));
        ui.selectable_value(
            &mut app.route_source,
            RouteSource::ImportKmlGpx,
            tr(ui, "Import KML / GPX", "Импорт KML / GPX"),
        )
        .on_hover_text(tr(ui, "Import track points from a GPX or KML file.", "Импортировать точки трека из GPX или KML."));
        ui.selectable_value(&mut app.route_source, RouteSource::DrawImport, tr(ui, "Draw route", "Нарисовать маршрут"))
            .on_hover_text(tr(ui, "Click on the map to place waypoints and build a custom polyline.",
                "Щёлкайте по карте, чтобы добавлять точки и построить маршрут."));
    });

    ui.separator();

    match app.route_source {
        RouteSource::Brouter => {
            // ── BRouter settings ──────────────────────────────────────────────
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Profile:", "Профиль:")).on_hover_text(tr(ui,
                    "Routing profile determines which roads/paths are used \
                         and how the route is calculated.",
                    "Профиль определяет, какие дороги и тропы используются при расчёте маршрута.",
                ));
                let language = language(ui);
                egui::ComboBox::from_id_salt("brouter_profile")
                    .selected_text(brouter_profile_label(&app.brouter_profile, language))
                    .show_ui(ui, |ui| {
                        for &(id, english, russian) in BROUTER_PROFILES {
                            ui.selectable_value(&mut app.brouter_profile, id.to_owned(), language.text(english, russian));
                        }
                    })
                    .response
                    .on_hover_text(tr(ui,
                        "Select a supported BRouter profile. The public service requires an internet connection.",
                        "Выберите поддерживаемый профиль BRouter. Для работы сервиса нужен интернет.",
                    ));
            });

            ui.separator();

            // ── BRouter: start / via / end coordinate inputs ──────────────────
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Start:", "Начало:")).on_hover_text(tr(
                    ui,
                    "Route start point.",
                    "Начальная точка маршрута.",
                ));
                ui.text_edit_singleline(&mut app.start.text)
                    .on_hover_text(tr(
                        ui,
                        "Enter coordinates as \"lat, lon\" in decimal degrees, \
                         e.g. 52.3731, 4.8934. You can also click on the map.",
                        "Введите широту и долготу в десятичных градусах через запятую, \
                     например 52.3731, 4.8934, или выберите точку на карте.",
                    ));
            });

            ui.add_space(4.0);
            ui.label(tr(ui, "Via points:", "Промежуточные точки:"))
                .on_hover_text(tr(
                    ui,
                    "Optional intermediate stops the route must pass through.",
                    "Если заданы, маршрут пройдёт через эти точки.",
                ));

            egui::ScrollArea::vertical()
                .max_height(100.0)
                .show(ui, |ui| {
                    for (i, via) in app.viapoints.iter_mut().enumerate() {
                        ui.horizontal(|ui| {
                            ui.label(tr_format!(ui, "Via {}:", "Точка {}:", i + 1));
                            ui.text_edit_singleline(&mut via.text).on_hover_text(tr(ui,
                                "Intermediate waypoint as \"lat, lon\" in decimal degrees.",
                                "Широта и долгота промежуточной точки в десятичных градусах через запятую.",
                            ));
                            if ui
                                .button("X")
                                .on_hover_text(tr(ui, "Remove this via point.", "Удалить промежуточную точку."))
                                .clicked()
                            {
                                actions.to_remove = Some(i);
                            }
                        });
                    }
                });

            if ui
                .button(tr(ui, "+ Add Via Point", "+ Добавить точку"))
                .on_hover_text(tr(
                    ui,
                    "Add another intermediate waypoint to the route.",
                    "Добавить промежуточную точку на маршруте.",
                ))
                .clicked()
            {
                actions.add_via = true;
            }

            ui.add_space(4.0);

            ui.horizontal(|ui| {
                ui.label(tr(ui, "End:", "Конец:")).on_hover_text(tr(
                    ui,
                    "Route end point.",
                    "Конечная точка маршрута.",
                ));
                ui.text_edit_singleline(&mut app.end.text).on_hover_text(tr(
                    ui,
                    "Enter coordinates as \"lat, lon\" in decimal degrees, \
                         e.g. 52.3731, 4.8934. You can also click on the map.",
                    "Введите широту и долготу в десятичных градусах через запятую, \
                     например 52.3731, 4.8934, или выберите точку на карте.",
                ));
            });

            ui.separator();

            show_velocity(ui, &mut app.velocity);

            ui.separator();
        }

        RouteSource::GeoJsonFile => {
            // ── GeoJSON file picker ───────────────────────────────────────────
            ui.horizontal(|ui| {
                ui.label(tr(ui, "GeoJSON file:", "Файл GeoJSON:"));
                let display = app
                    .route_geojson_path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tr(ui, "None selected", "Файл не выбран").to_owned());
                ui.label(egui::RichText::new(display).monospace().weak());
                let btn_label = if app.route_geojson_dialog.is_some() {
                    "…"
                } else {
                    tr(ui, "Browse…", "Обзор…")
                };
                if ui
                    .add_enabled(
                        app.route_geojson_dialog.is_none(),
                        egui::Button::new(btn_label),
                    )
                    .on_hover_text(tr(ui,
                        "Select a GeoJSON file whose LineString geometry will be used as the route.",
                        "Выберите файл GeoJSON, в котором маршрут задан геометрией LineString.",
                    ))
                    .clicked()
                {
                    actions.open_geojson_dialog = true;
                }
            });

            ui.separator();

            show_velocity(ui, &mut app.velocity);
        }

        RouteSource::DrawImport => {
            // ── Draw route ────────────────────────────────────────────────────
            ui.label(tr(
                ui,
                "Click on the map to place waypoints one by one.",
                "Щёлкайте по карте, чтобы последовательно добавить точки маршрута.",
            ));
            ui.add_space(4.0);

            let n = app.draw_route_points.len();
            ui.horizontal(|ui| {
                ui.label(point_count(ui, n, false));
                if ui
                    .add_enabled(n > 0, egui::Button::new(tr(ui, "Undo", "Отменить")))
                    .on_hover_text(tr(ui, "Remove the last point", "Удалить последнюю точку"))
                    .clicked()
                {
                    actions.draw_undo_last = true;
                }
                if ui
                    .add_enabled(n > 0, egui::Button::new(tr(ui, "Clear", "Очистить")))
                    .on_hover_text(tr(ui, "Remove all points", "Удалить все точки"))
                    .clicked()
                {
                    actions.draw_clear = true;
                }
            });

            if let Some(err) = &app.draw_route_status {
                ui.colored_label(egui::Color32::RED, err.text(language(ui)));
            }

            ui.separator();

            ui.separator();

            show_velocity(ui, &mut app.velocity);
        }

        RouteSource::ImportKmlGpx => {
            // ── Import KML / GPX ──────────────────────────────────────────────
            ui.label(tr(
                ui,
                "Select a GPX or KML file to use as the route.",
                "Выберите файл GPX или KML с маршрутом.",
            ));
            ui.add_space(4.0);

            ui.horizontal(|ui| {
                let file_label = app
                    .draw_import_path
                    .as_deref()
                    .and_then(|p| p.file_name())
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_else(|| tr(ui, "No file selected", "Файл не выбран").to_owned());
                ui.label(egui::RichText::new(file_label).monospace().weak())
                    .on_hover_text(tr(
                        ui,
                        "Currently imported GPX or KML file.",
                        "Текущий импортированный файл GPX или KML.",
                    ));
                let importing = app.draw_import_dialog.is_some();
                let btn_label = if importing {
                    "…"
                } else {
                    tr(ui, "Browse…", "Обзор…")
                };
                if ui
                    .add_enabled(!importing, egui::Button::new(btn_label))
                    .on_hover_text(tr(
                        ui,
                        "Select a .gpx or .kml file to import its track as the route.",
                        "Выберите файл .gpx или .kml, чтобы импортировать трек как маршрут.",
                    ))
                    .clicked()
                {
                    actions.draw_open_import_dialog = true;
                }
            });

            let n = app.draw_route_points.len();
            if n > 0 {
                ui.label(point_count(ui, n, true));
            }

            if let Some(err) = &app.draw_route_status {
                ui.colored_label(egui::Color32::RED, err.text(language(ui)));
            }

            ui.separator();

            show_velocity(ui, &mut app.velocity);
        }
    }

    ui.separator();

    let working = matches!(app.status, AppStatus::Working);
    let can_generate = !working
        && match app.route_source {
            RouteSource::DrawImport | RouteSource::ImportKmlGpx => app.draw_route_points.len() >= 2,
            _ => true,
        };
    if ui
        .add_enabled(can_generate, egui::Button::new(tr(ui, "Generate User Motion File", "Создать файл движения")))
        .on_hover_text(tr(ui,
            "Fetch the route, segmentize it at the given velocity, \
             and write the ECEF transmit points to {route_name}.csv \
             and the GeoJSON to {route_name}.geojson.",
            "Разбить маршрут на точки с учётом заданной скорости, \
             записать координаты ECEF в {route_name}.csv и сохранить линию маршрута в {route_name}.geojson.",
        ))
        .clicked()
    {
        actions.do_generate = true;
    }

    ui.separator();

    match &app.status {
        AppStatus::Idle => {
            ui.label(tr(ui, "Ready.", "Готово к запуску."));
        }
        AppStatus::Working => {
            ui.label(tr(ui, "Working…", "Выполняется…"));
        }
        AppStatus::Done(count) => {
            let name = app.route_name.trim();
            ui.colored_label(
                egui::Color32::GREEN,
                tr_format!(
                    ui,
                    "Done — {count} transmit points written to {name}.csv / {name}.geojson",
                    "Готово. Записано точек: {count}. Файлы: {name}.csv и {name}.geojson"
                ),
            );
        }
        AppStatus::Error(msg) => {
            let msg = msg.text(language(ui));
            ui.colored_label(
                egui::Color32::RED,
                tr_format!(ui, "Error: {msg}", "Ошибка: {msg}"),
            );
        }
    }
}

fn show_velocity(ui: &mut egui::Ui, velocity: &mut String) {
    ui.horizontal(|ui| {
        ui.label(tr(ui, "Velocity:", "Скорость:")).on_hover_text(tr(
            ui,
            "Simulated movement speed used to compute the transmit-point spacing.",
            "Скорость движения, по которой рассчитывается расстояние между точками маршрута.",
        ));
        ui.add(egui::TextEdit::singleline(velocity).desired_width(60.0))
            .on_hover_text(tr(
                ui,
                "Speed in km/h, e.g. 50.",
                "Скорость в км/ч, например 50.",
            ));
        ui.label(tr(ui, "km/h", "км/ч"));
    });
}
