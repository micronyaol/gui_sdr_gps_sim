//! Manage Waypoints page - the waypoint table, add form, and picker map.

use eframe::egui;
use egui_extras::Column;
use walkers::{HttpTiles, Map, lat_lon};

use crate::app::{MyApp, UiError};
use crate::map_plugin::{ClickCapturePlugin, WaypointMarkerPlugin};
use crate::ui::language::{language, tr};
use crate::ui::widgets::{add_map_zoom_controls, map_split, page_heading, sortable_header_text};
use crate::waypoint::Waypoint;

/// Deferred mutations requested by the waypoint-manager page UI.
#[derive(Default)]
pub(crate) struct WaypointPageActions {
    pub(crate) edit_index: Option<usize>,
    pub(crate) delete_index: Option<usize>,
    /// Row that was clicked (to select and center map on).
    pub(crate) select_index: Option<usize>,
    pub(crate) save: bool,
}

pub(crate) fn show_waypoints_page(app: &mut MyApp, ui: &mut egui::Ui) -> WaypointPageActions {
    let mut actions = WaypointPageActions::default();

    let title = tr(ui, "Waypoint Manager", "Путевые точки");
    page_heading(ui, title);

    map_split(
        ui,
        "waypoint_split",
        &mut (app, &mut actions),
        |state, ui| {
            let app = &mut *state.0;
            let mut markers = Vec::new();
            if let Some(wp) = app.wp_selected_row.and_then(|idx| app.waypoints.get(idx)) {
                markers.push((
                    lat_lon(wp.lat, wp.lon),
                    egui::Color32::from_rgb(70, 150, 255),
                ));
            }
            if let Ok(coords) = crate::geo::parse_coords(&app.new_waypoint_coords) {
                if let [lat, lon, ..] = coords.as_slice() {
                    if (-90.0..=90.0).contains(lat) && (-180.0..=180.0).contains(lon) {
                        markers.push((lat_lon(*lat, *lon), egui::Color32::from_rgb(255, 140, 0)));
                    }
                }
            }
            ensure_wp_map_tiles(app, ui.ctx());
            show_wp_map_widget(
                &mut app.wp_map_tiles,
                &mut app.wp_map_memory,
                &mut app.wp_map_clicked,
                &markers,
                ui,
            );
            if let Some(click) = app.wp_map_clicked.take() {
                app.new_waypoint_coords =
                    format!("{:.6}, {:.6}", click.position.y(), click.position.x());
                app.new_waypoint_coord_error = None;
            }
        },
        |state, ui| {
            let app = &mut *state.0;
            let actions = &mut *state.1;
            ui.horizontal(|ui| {
                ui.label(tr(ui, "Filter:", "Фильтр:")).on_hover_text(tr(
                    ui,
                    "Type to filter the waypoint list by name, location, or category.",
                    "Введите название, место или категорию для поиска путевых точек.",
                ));
                ui.add(
                    egui::TextEdit::singleline(&mut app.filter_text)
                        .hint_text(tr(
                            ui,
                            "Search by name or location…",
                            "Поиск по названию или месту…",
                        ))
                        .desired_width(220.0),
                )
                .on_hover_text(tr(
                    ui,
                    "Filter waypoints by name, location, or category (case-insensitive).",
                    "Фильтр по названию, месту или категории без учёта регистра.",
                ));
            });

            ui.add_space(4.0);
            show_waypoint_table(app, ui, actions);
            ui.add_space(6.0);

            ui.add_space(8.0);

            ui.group(|ui| {
                let heading = if app.editing_index.is_some() {
                    tr(ui, "Edit Waypoint", "Редактирование путевой точки")
                } else {
                    tr(ui, "Add New Waypoint", "Новая путевая точка")
                };
                ui.heading(heading);
                ui.add_space(4.0);
                show_add_waypoint_form(app, ui);
            });

            ui.add_space(8.0);

            if ui
                .button(tr(ui, "Save Changes", "Сохранить изменения"))
                .on_hover_text(tr(
                    ui,
                    "Persist all waypoints to disk (waypoint/ directory).",
                    "Сохранить все путевые точки на диск (каталог waypoint/).",
                ))
                .clicked()
            {
                actions.save = true;
            }
        },
    );

    actions
}

/// Lazily initialises the HTTP tile fetcher for the waypoint-manager map.
pub(crate) fn ensure_wp_map_tiles(app: &mut MyApp, ctx: &egui::Context) {
    if app.wp_map_tiles.is_none() {
        app.wp_map_tiles = Some(crate::ui::widgets::new_map_tiles(ctx));
    }
}

/// Renders the waypoint-manager OSM map widget with optional markers.
pub(crate) fn show_wp_map_widget(
    map_tiles: &mut Option<HttpTiles>,
    map_memory: &mut walkers::MapMemory,
    map_clicked: &mut Option<crate::map_plugin::ClickResult>,
    markers: &[(walkers::Position, egui::Color32)],
    ui: &mut egui::Ui,
) {
    // Follow my_position initially; after center_at() is called it becomes Exact.
    let my_position = lat_lon(52.37308687621991, 4.893432625781817); // Amsterdam fallback

    let map = Map::new(
        map_tiles.as_mut().map(|t| t as &mut dyn walkers::Tiles),
        map_memory,
        my_position,
    )
    .zoom_gesture(true)
    .zoom_with_ctrl(false)
    .panning(false)
    .with_plugin(ClickCapturePlugin { out: map_clicked })
    .with_plugin(WaypointMarkerPlugin { markers });

    let available_width = ui.available_width();
    let map_response = ui.add_sized([available_width, ui.available_height()], map);
    add_map_zoom_controls(ui, map_response.rect, "wp_map_zoom", map_memory);
}

#[expect(
    clippy::too_many_lines,
    reason = "table with 7 columns, sortable headers, and filter/sort snapshot logic is inherently long"
)]
pub(crate) fn show_waypoint_table(
    app: &mut MyApp,
    ui: &mut egui::Ui,
    actions: &mut WaypointPageActions,
) {
    // Build a filtered + sorted snapshot for display. Cloning avoids borrow
    // conflicts when the edit/delete buttons resolve original indices.
    let filter = app.filter_text.to_lowercase();
    let language = language(ui);
    let mut display: Vec<Waypoint> = app
        .waypoints
        .iter()
        .filter(|w| {
            filter.is_empty()
                || w.name.to_lowercase().contains(&filter)
                || w.location.to_lowercase().contains(&filter)
                || w.category.to_lowercase().contains(&filter)
        })
        .cloned()
        .collect();

    if let Some(col) = app.sort_column {
        display.sort_by(|a, b| {
            let ord = match col {
                0 => a.name.cmp(&b.name),
                1 => a.location.cmp(&b.location),
                2 => a.category.cmp(&b.category),
                3 => a
                    .lat
                    .partial_cmp(&b.lat)
                    .unwrap_or(std::cmp::Ordering::Equal),
                4 => a
                    .lon
                    .partial_cmp(&b.lon)
                    .unwrap_or(std::cmp::Ordering::Equal),
                _ => std::cmp::Ordering::Equal,
            };
            if app.sort_ascending {
                ord
            } else {
                ord.reverse()
            }
        });
    }

    egui::ScrollArea::vertical()
        .max_height(280.0)
        .show(ui, |ui| {
            egui_extras::TableBuilder::new(ui)
                .column(Column::initial(160.0).at_least(100.0)) // Name
                .column(Column::initial(160.0).at_least(100.0)) // Location
                .column(Column::initial(120.0).at_least(80.0)) // Category
                .column(Column::initial(100.0).at_least(70.0)) // Latitude
                .column(Column::initial(100.0).at_least(70.0)) // Longitude
                .column(Column::initial(60.0).at_least(50.0)) // Edit
                .column(Column::initial(60.0).at_least(50.0)) // Delete
                .sense(egui::Sense::click())
                .resizable(true)
                .striped(true)
                .header(24.0, |mut row| {
                    row.col(|ui| {
                        sortable_header_text(
                            ui,
                            language.text("Name", "Название"),
                            0,
                            &mut app.sort_column,
                            &mut app.sort_ascending,
                        );
                    });
                    row.col(|ui| {
                        sortable_header_text(
                            ui,
                            language.text("Location", "Место"),
                            1,
                            &mut app.sort_column,
                            &mut app.sort_ascending,
                        );
                    });
                    row.col(|ui| {
                        sortable_header_text(
                            ui,
                            language.text("Category", "Категория"),
                            2,
                            &mut app.sort_column,
                            &mut app.sort_ascending,
                        );
                    });
                    row.col(|ui| {
                        sortable_header_text(
                            ui,
                            language.text("Latitude", "Широта"),
                            3,
                            &mut app.sort_column,
                            &mut app.sort_ascending,
                        );
                    });
                    row.col(|ui| {
                        sortable_header_text(
                            ui,
                            language.text("Longitude", "Долгота"),
                            4,
                            &mut app.sort_column,
                            &mut app.sort_ascending,
                        );
                    });
                    row.col(|ui| {
                        ui.strong(tr(ui, "Edit", "Правка"));
                    });
                    row.col(|ui| {
                        ui.strong(tr(ui, "Delete", "Удалить"));
                    });
                })
                .body(|mut body| {
                    for waypoint in &display {
                        // Resolve to the original index (filter/sort may have reordered).
                        let orig_idx = app.waypoints.iter().position(|w| {
                            w.name == waypoint.name
                                && w.lat == waypoint.lat
                                && w.lon == waypoint.lon
                        });
                        body.row(28.0, |mut row| {
                            row.set_selected(app.wp_selected_row == orig_idx && orig_idx.is_some());

                            row.col(|ui| {
                                ui.label(&waypoint.name);
                            });
                            row.col(|ui| {
                                ui.label(&waypoint.location);
                            });
                            row.col(|ui| {
                                ui.label(&waypoint.category);
                            });
                            row.col(|ui| {
                                ui.label(format!("{:.6}", waypoint.lat));
                            });
                            row.col(|ui| {
                                ui.label(format!("{:.6}", waypoint.lon));
                            });

                            let mut action_clicked = false;
                            row.col(|ui| {
                                if ui
                                    .small_button(tr(ui, "Edit", "Правка"))
                                    .on_hover_text(tr(
                                        ui,
                                        "Load this waypoint into the edit form below.",
                                        "Открыть путевую точку в форме редактирования ниже.",
                                    ))
                                    .clicked()
                                {
                                    actions.edit_index = orig_idx;
                                    actions.select_index = orig_idx;
                                    action_clicked = true;
                                }
                            });
                            row.col(|ui| {
                                if ui
                                    .small_button(
                                        egui::RichText::new(tr(ui, "Delete", "Удалить"))
                                            .color(egui::Color32::from_rgb(200, 60, 60)),
                                    )
                                    .on_hover_text(tr(
                                        ui,
                                        "Permanently delete this waypoint.",
                                        "Удалить путевую точку без возможности восстановления.",
                                    ))
                                    .clicked()
                                {
                                    actions.delete_index = orig_idx;
                                    action_clicked = true;
                                }
                            });

                            // Row click (on data cells) selects and centers map.
                            if !action_clicked && row.response().clicked() {
                                actions.select_index = orig_idx;
                            }
                        });
                    }
                });
        });
}

fn show_waypoint_fields(app: &mut MyApp, ui: &mut egui::Ui) {
    egui::Grid::new("add_waypoint_grid")
        .num_columns(2)
        .spacing([8.0, 6.0])
        .show(ui, |ui| {
            ui.label(tr(
                ui,
                "Coordinates (lat, lon):",
                "Координаты (шир., долг.):",
            ))
            .on_hover_text(tr(
                ui,
                "WGS-84 latitude and longitude in decimal degrees. \
                     You can also click on the map to fill this field automatically.",
                "Широта и долгота WGS-84 в десятичных градусах. \
                 Можно щёлкнуть по карте, чтобы заполнить поле автоматически.",
            ));
            ui.add(
                egui::TextEdit::singleline(&mut app.new_waypoint_coords)
                    .hint_text(tr(ui, "e.g. 52.3731, 4.8934", "Например, 52.3731, 4.8934"))
                    .desired_width(220.0),
            )
            .on_hover_text(tr(
                ui,
                "Enter as \"lat, lon\" in decimal degrees, e.g. 52.3731, 4.8934. \
                 Or click on the map above.",
                "Введите широту и долготу в десятичных градусах через запятую, \
                 например 52.3731, 4.8934, или выберите точку на карте.",
            ));
            ui.end_row();

            ui.label(tr(ui, "Name:", "Название:")).on_hover_text(tr(
                ui,
                "Short identifying name for the waypoint.",
                "Короткое название путевой точки.",
            ));
            ui.text_edit_singleline(&mut app.new_waypoint.name)
                .on_hover_text(tr(
                    ui,
                    "A short, unique name for this waypoint.",
                    "Короткое уникальное название путевой точки.",
                ));
            ui.end_row();

            ui.label(tr(ui, "Location:", "Место:")).on_hover_text(tr(
                ui,
                "City, area, or place description for the waypoint.",
                "Город, район или описание места.",
            ));
            ui.text_edit_singleline(&mut app.new_waypoint.location)
                .on_hover_text(tr(
                    ui,
                    "Human-readable description of the location, e.g. \"Amsterdam, NL\".",
                    "Описание места, например «Амстердам, Нидерланды».",
                ));
            ui.end_row();

            ui.label(tr(ui, "Category:", "Категория:"))
                .on_hover_text(tr(
                    ui,
                    "Tag used to group waypoints, e.g. \"Airport\", \"Home\", \"Test\".",
                    "Метка для группировки точек, например «Аэропорт», «Дом» или «Тест».",
                ));
            ui.text_edit_singleline(&mut app.new_waypoint.category)
                .on_hover_text(tr(
                    ui,
                    "Category label for filtering and grouping, e.g. \"Airport\" or \"City\".",
                    "Категория для фильтрации и группировки, например «Аэропорт» или «Город».",
                ));
            ui.end_row();
        });
}

/// Renders the add / edit waypoint form and applies changes immediately.
pub(crate) fn show_add_waypoint_form(app: &mut MyApp, ui: &mut egui::Ui) {
    show_waypoint_fields(app, ui);
    if let Some(err) = &app.new_waypoint_coord_error {
        ui.label(
            egui::RichText::new(err.text(language(ui)))
                .color(egui::Color32::RED)
                .small(),
        );
    }

    ui.add_space(4.0);

    let btn_label = if app.editing_index.is_some() {
        tr(ui, "Update Waypoint", "Обновить путевую точку")
    } else {
        tr(ui, "Add Waypoint", "Добавить путевую точку")
    };

    if ui
        .button(btn_label)
        .on_hover_text(if app.editing_index.is_some() {
            tr(
                ui,
                "Save changes to the selected waypoint.",
                "Сохранить изменения выбранной путевой точки.",
            )
        } else {
            tr(
                ui,
                "Add a new waypoint to the list using the fields above.",
                "Добавить путевую точку с указанными данными.",
            )
        })
        .clicked()
    {
        let wp = &app.new_waypoint;
        let all_fields_filled =
            !wp.name.is_empty() && !wp.location.is_empty() && !wp.category.is_empty();

        match crate::geo::parse_coords(&app.new_waypoint_coords) {
            Ok(coords) => {
                if let [lat, lon, ..] = coords.as_slice() {
                    if all_fields_filled {
                        app.new_waypoint.lat = *lat;
                        app.new_waypoint.lon = *lon;
                        app.new_waypoint_coord_error = None;
                        app.waypoints.push(app.new_waypoint.clone());
                        if let Some(index) = app.editing_index.take() {
                            app.delete_waypoint(index);
                        }
                        app.new_waypoint = Waypoint::default();
                        app.new_waypoint_coords = String::new();
                    }
                } else {
                    app.new_waypoint_coord_error =
                        Some(UiError::new("Enter lat, lon", "Введите широту и долготу."));
                }
            }
            Err(e) => {
                app.new_waypoint_coord_error =
                    Some(UiError::new(e.to_string(), "Неверный формат координат."));
            }
        }
    }

    if app.editing_index.is_some()
        && ui
            .button(tr(ui, "Cancel Edit", "Отменить правку"))
            .on_hover_text(tr(
                ui,
                "Discard edits and return to the Add New Waypoint form.",
                "Отменить изменения и вернуться к добавлению путевой точки.",
            ))
            .clicked()
    {
        app.editing_index = None;
        app.new_waypoint = Waypoint::default();
        app.new_waypoint_coords = String::new();
        app.new_waypoint_coord_error = None;
    }
}
