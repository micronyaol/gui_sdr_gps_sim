//! Manage UMF Routes page - the saved-route library table.

use crate::ui::language::{point_count, tr, tr_format};
use eframe::egui;
use walkers::{Map, lat_lon};

use crate::app::MyApp;
use crate::map_plugin::{EditableRoutePlugin, RouteLinePlugin};
use crate::ui::widgets::{add_map_zoom_controls, format_duration, map_split, page_heading};

/// Deferred mutations requested by the route-manager page.
#[derive(Default)]
pub(crate) struct RouteLibraryActions {
    /// Row that was clicked (select for preview).
    pub(crate) select_row: Option<usize>,
    /// Row whose "Delete" button was pressed.
    pub(crate) delete_row: Option<usize>,
    /// Row whose "Edit" button was pressed.
    pub(crate) edit_row: Option<usize>,
    /// "Done" pressed in the route editor — dismiss editor.
    pub(crate) done_editing: bool,
    /// "Open in Draw Route" pressed — transfer edited route and navigate.
    pub(crate) open_in_draw: bool,
}

#[expect(
    clippy::too_many_lines,
    reason = "route preview and editor share page actions"
)]
pub(crate) fn show_routes_page(app: &mut MyApp, ui: &mut egui::Ui) -> RouteLibraryActions {
    let mut actions = RouteLibraryActions::default();

    // ── Edit mode ─────────────────────────────────────────────────────────────
    if let Some(idx) = app.lib_edit_entry_idx {
        let route_name = app
            .library
            .get(idx)
            .map(|e| e.name.clone())
            .unwrap_or_default();

        let title = tr_format!(
            ui,
            "Edit Route: {route_name}",
            "Редактирование маршрута: {route_name}"
        );
        page_heading(ui, &title);
        map_split(
            ui,
            "library_edit_split",
            &mut (app, &mut actions),
            |state, ui| {
                let app = &mut *state.0;
                if app.lib_edit_map_tiles.is_none() {
                    app.lib_edit_map_tiles = Some(crate::ui::widgets::new_map_tiles(ui.ctx()));
                }
                let center = app
                    .lib_edit_points
                    .first()
                    .copied()
                    .unwrap_or_else(|| lat_lon(52.37308687621991, 4.893432625781817));
                let map = Map::new(
                    app.lib_edit_map_tiles
                        .as_mut()
                        .map(|t| t as &mut dyn walkers::Tiles),
                    &mut app.lib_edit_map_memory,
                    center,
                )
                .zoom_gesture(true)
                .zoom_with_ctrl(false)
                .panning(false)
                .with_plugin(EditableRoutePlugin {
                    points: &mut app.lib_edit_points,
                });
                let map_response = ui.add_sized(ui.available_size(), map);
                add_map_zoom_controls(
                    ui,
                    map_response.rect,
                    "lib_edit_map_zoom",
                    &mut app.lib_edit_map_memory,
                );
            },
            |state, ui| {
                let app = &mut *state.0;
                let actions = &mut *state.1;
                ui.label(egui::RichText::new(tr(ui,
                    "Drag vertices to reposition them.  Click on the map to add a point at the end.",
                    "Перетаскивайте вершины, чтобы перемещать их. Щёлкните по карте, чтобы добавить точку в конец маршрута.",
                )).weak());

                let n = app.lib_edit_points.len();
                ui.label(point_count(ui, n, false));

                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if ui
                        .button(tr(ui, "Done", "Готово"))
                        .on_hover_text(tr(
                            ui,
                            "Finish editing and return to the route library view.",
                            "Завершить редактирование и вернуться к библиотеке маршрутов.",
                        ))
                        .clicked()
                    {
                        actions.done_editing = true;
                    }
                    if ui
                        .add_enabled(
                            n >= 2,
                            egui::Button::new(tr(
                                ui,
                                "Open in Draw Route",
                                "Открыть в редакторе маршрута",
                            )),
                        )
                        .on_hover_text(tr(
                            ui,
                            "Transfer the edited route to Create UMF Route → Draw route \
                     so it can be re-segmentized and saved as a new CSV.",
                            "Перенести маршрут в «Создание маршрута UMF → Нарисовать маршрут», \
                             чтобы пересчитать точки и сохранить новый CSV.",
                        ))
                        .clicked()
                    {
                        actions.open_in_draw = true;
                    }
                });
            },
        );

        return actions;
    }

    // ── Normal library view ───────────────────────────────────────────────────
    let title = tr(ui, "Manage UMF Routes", "Библиотека маршрутов UMF");
    page_heading(ui, title);

    map_split(
        ui,
        "library_split",
        &mut (app, &mut actions),
        |state, ui| {
            let app = &mut *state.0;
            if app.lib_map_tiles.is_none() {
                app.lib_map_tiles = Some(crate::ui::widgets::new_map_tiles(ui.ctx()));
            }

            let points: Vec<walkers::Position> = app.lib_route_points.clone();
            let map = walkers::Map::new(
                app.lib_map_tiles
                    .as_mut()
                    .map(|t| t as &mut dyn walkers::Tiles),
                &mut app.lib_map_memory,
                lat_lon(52.37308687621991, 4.893432625781817),
            )
            .zoom_gesture(true)
            .zoom_with_ctrl(false)
            .panning(false)
            .with_plugin(RouteLinePlugin { points: &points });

            let map_response = ui.add_sized(ui.available_size(), map);
            add_map_zoom_controls(
                ui,
                map_response.rect,
                "lib_map_zoom",
                &mut app.lib_map_memory,
            );
        },
        |state, ui| {
            show_library_table(state.0, ui, state.1);
            if state.0.lib_route_points.is_empty() {
                ui.label(
                    egui::RichText::new(tr(
                        ui,
                        "Select a route to preview it on the map.",
                        "Выберите маршрут, чтобы посмотреть его на карте.",
                    ))
                    .weak(),
                );
            }
        },
    );

    actions
}

pub(crate) fn show_library_table(
    app: &MyApp,
    ui: &mut egui::Ui,
    actions: &mut RouteLibraryActions,
) {
    if app.library.is_empty() {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new(tr(
                ui,
                "No routes in library. Press \"Rescan Library\" to populate.",
                "В библиотеке пока нет маршрутов.",
            ))
            .weak(),
        );
        return;
    }

    egui::ScrollArea::vertical()
        .max_height(280.0)
        .show(ui, |ui| {
            egui_extras::TableBuilder::new(ui)
                .column(egui_extras::Column::initial(200.0).at_least(120.0)) // Name
                .column(egui_extras::Column::initial(110.0).at_least(80.0)) // Distance
                .column(egui_extras::Column::initial(110.0).at_least(80.0)) // Duration
                .column(egui_extras::Column::initial(110.0).at_least(80.0)) // Velocity
                .column(egui_extras::Column::initial(60.0).at_least(50.0)) // Edit
                .column(egui_extras::Column::initial(60.0).at_least(50.0)) // Delete
                .sense(egui::Sense::click())
                .resizable(true)
                .striped(true)
                .header(24.0, |mut row| {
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
                    row.col(|ui| {
                        ui.strong(tr(ui, "Edit", "Правка"));
                    });
                    row.col(|ui| {
                        ui.strong(tr(ui, "Delete", "Удалить"));
                    });
                })
                .body(|mut body| {
                    for (i, entry) in app.library.iter().enumerate() {
                        body.row(24.0, |mut row| {
                            row.set_selected(app.library_selected_row == Some(i));

                            row.col(|ui| {
                                ui.label(&entry.name);
                            });
                            row.col(|ui| {
                                ui.label(tr_format!(ui, "{:.2} km", "{:.2} км", entry.distance_m / 1000.0));
                            });
                            row.col(|ui| {
                                ui.label(format_duration(entry.duration_s));
                            });
                            row.col(|ui| {
                                ui.label(tr_format!(ui, "{:.1} km/h", "{:.1} км/ч", entry.velocity_kmh));
                            });
                            row.col(|ui| {
                                if ui
                                    .small_button(tr(ui, "Edit", "Правка"))
                                    .on_hover_text(tr(ui,
                                        "Open this route in the map editor to drag/add vertices.",
                                        "Открыть маршрут в редакторе карты, чтобы перемещать и добавлять вершины.",
                                    ))
                                    .clicked()
                                {
                                    actions.edit_row = Some(i);
                                }
                            });
                            row.col(|ui| {
                                if ui
                                    .small_button(
                                        egui::RichText::new(tr(ui, "Delete", "Удалить"))
                                            .color(egui::Color32::from_rgb(200, 60, 60)),
                                    )
                                    .on_hover_text(tr(ui,
                                        "Permanently delete this route's CSV and GeoJSON files.",
                                        "Удалить файлы CSV и GeoJSON этого маршрута без возможности восстановления.",
                                    ))
                                    .clicked()
                                {
                                    actions.delete_row = Some(i);
                                }
                            });

                            if row.response().clicked() {
                                actions.select_row = Some(i);
                            }
                        });
                    }
                });
        });
}
