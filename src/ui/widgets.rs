//! Small presentation helpers shared by more than one page.
//!
//! Everything here is purely visual: it renders, and mutates nothing beyond
//! the widget-local values passed to it.

use eframe::egui;

use crate::ui::language::{tr, tr_format};

/// Creates an application window with a non-collapsible title bar.
#[expect(
    clippy::disallowed_methods,
    reason = "This is the single approved constructor for application windows."
)]
pub(crate) fn app_window<'open>(title: impl Into<egui::WidgetText>) -> egui::Window<'open> {
    egui::Window::new(title).collapsible(false)
}

pub(crate) fn status_message(
    ui: &mut egui::Ui,
    text: impl Into<egui::RichText>,
    color: egui::Color32,
) -> egui::Response {
    ui.colored_label(color, text)
}

pub(crate) fn map_position(lat: &str, lon: &str) -> Option<walkers::Position> {
    let (lat, lon) = crate::geo::parse_lat_lon(lat, lon)?;
    Some(walkers::lat_lon(lat, lon))
}

pub(crate) fn new_map_tiles(ctx: &egui::Context) -> walkers::HttpTiles {
    let style = if ctx.global_style().visuals.dark_mode {
        dark_map_style()
    } else {
        light_map_style()
    };
    match crate::offline_map::LocalFirstSource::new() {
        Some(source) => walkers::HttpTiles::with_options_and_style(
            source,
            walkers::HttpOptions::default(),
            style,
            ctx.clone(),
        ),
        None => walkers::HttpTiles::with_options_and_style(
            crate::offline_map::OnlineOpenFreeMap,
            walkers::HttpOptions::default(),
            style,
            ctx.clone(),
        ),
    }
}

pub(crate) fn map_split<T>(
    ui: &mut egui::Ui,
    id: &str,
    state: &mut T,
    map: impl FnOnce(&mut T, &mut egui::Ui),
    controls: impl FnOnce(&mut T, &mut egui::Ui),
) {
    /// Minimum width kept for the controls column beside the map.
    const CONTROLS_MIN_WIDTH: f32 = 320.0;
    let width = ui.available_width();
    let height = (ui.clip_rect().bottom() - ui.cursor().top() - ui.spacing().item_spacing.y - 2.0)
        .max(150.0);
    ui.allocate_ui_with_layout(
        egui::vec2(width, height),
        egui::Layout::top_down(egui::Align::Min),
        |ui| {
            egui::Panel::left(egui::Id::new(id))
                .resizable(true)
                .default_size(width * 0.5)
                .size_range(120.0..=(width - CONTROLS_MIN_WIDTH).max(120.0))
                .show(ui, |ui| {
                    ui.set_min_width(ui.available_width());
                    map(state, ui);
                });
            egui::CentralPanel::default().show(ui, |ui| {
                egui::ScrollArea::both()
                    .id_salt(egui::Id::new(id).with("controls"))
                    .auto_shrink([false; 2])
                    .show(ui, |ui| controls(state, ui));
            });
        },
    );
}

fn dark_map_style() -> walkers::Style {
    serde_json::from_str(
        r##"{"layers":[
          {"type":"background","paint":{"background-color":"#171c22"}},
          {"type":"fill","source-layer":"landcover","paint":{"fill-color":"#2b4934"}},
          {"type":"fill","source-layer":"landuse","paint":{"fill-color":"#42473d"}},
          {"type":"fill","source-layer":"water","paint":{"fill-color":"#123b54"}},
          {"type":"line","source-layer":"waterway","paint":{"line-color":"#317e9f","line-width":1.4}},
          {"type":"fill","source-layer":"building","paint":{"fill-color":"#535b63"}},
          {"type":"line","source-layer":"boundary","paint":{"line-color":"#848e98","line-width":1}},
          {"type":"line","source-layer":"transportation","filter":["in","class","motorway","trunk","primary"],"paint":{"line-color":"#e2a565","line-width":2.2}},
          {"type":"line","source-layer":"transportation","filter":["in","class","secondary","tertiary"],"paint":{"line-color":"#c0a57b","line-width":1.6}},
          {"type":"line","source-layer":"transportation","filter":["in","class","minor","service","track"],"paint":{"line-color":"#8c939a","line-width":1}},
          {"type":"symbol","source-layer":"place","filter":["==","class","country"],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":12},"paint":{"text-color":"#eeeeee"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","state"],[">=",["zoom"],5]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":11},"paint":{"text-color":"#dddddd"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","city"],[">=",["zoom"],6]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":10},"paint":{"text-color":"#eeeeee"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","town"],[">=",["zoom"],9]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":9},"paint":{"text-color":"#dddddd"}}
        ]}"##,
    )
    .expect("embedded dark map style must be valid")
}

fn light_map_style() -> walkers::Style {
    serde_json::from_str(
        r##"{"layers":[
          {"type":"background","paint":{"background-color":"#f6f3eb"}},
          {"type":"fill","source-layer":"landcover","paint":{"fill-color":"#d6e8cd"}},
          {"type":"fill","source-layer":"landuse","paint":{"fill-color":"#ece5d6"}},
          {"type":"fill","source-layer":"water","paint":{"fill-color":"#a9d8e9"}},
          {"type":"line","source-layer":"waterway","paint":{"line-color":"#4d9bb8","line-width":1.4}},
          {"type":"fill","source-layer":"building","paint":{"fill-color":"#d0c6b7"}},
          {"type":"line","source-layer":"boundary","paint":{"line-color":"#777d84","line-width":1}},
          {"type":"line","source-layer":"transportation","filter":["in","class","motorway","trunk","primary"],"paint":{"line-color":"#cf7740","line-width":2.2}},
          {"type":"line","source-layer":"transportation","filter":["in","class","secondary","tertiary"],"paint":{"line-color":"#a98252","line-width":1.6}},
          {"type":"line","source-layer":"transportation","filter":["in","class","minor","service","track"],"paint":{"line-color":"#89837a","line-width":1}},
          {"type":"symbol","source-layer":"place","filter":["==","class","country"],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":12},"paint":{"text-color":"#343a40"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","state"],[">=",["zoom"],5]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":11},"paint":{"text-color":"#4a4a4a"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","city"],[">=",["zoom"],6]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":10},"paint":{"text-color":"#343a40"}},
          {"type":"symbol","source-layer":"place","filter":["all",["==","class","town"],[">=",["zoom"],9]],"layout":{"text-field":["coalesce",["get","name:latin"],["get","name_en"],["get","name"]],"text-size":9},"paint":{"text-color":"#4a4a4a"}}
        ]}"##,
    )
    .expect("embedded light map style must be valid")
}

/// Renders `+`/`-` zoom buttons overlaid in the top-left corner of a map widget.
///
/// The buttons are rendered inside a semi-transparent floating [`egui::Area`] so
/// they stay on top of the map tiles.  `id` must be unique per map instance.
pub(crate) fn add_map_zoom_controls(
    parent: &egui::Ui,
    map_rect: egui::Rect,
    id: &str,
    map_memory: &mut walkers::MapMemory,
) {
    let ctx = parent.ctx();
    let clip_rect = parent.clip_rect().intersect(map_rect);
    egui::Area::new(egui::Id::new(id))
        .fixed_pos(map_rect.min + egui::vec2(8.0, 8.0))
        .constrain(false)
        .order(egui::Order::Foreground)
        .interactable(true)
        .show(ctx, |ui| {
            ui.set_clip_rect(clip_rect);
            egui::Frame::popup(ui.style()).show(ui, |ui| {
                ui.set_min_width(28.0);
                if ui
                    .button(" + ")
                    .on_hover_text(tr(ui, "Zoom in", "Приблизить"))
                    .clicked()
                {
                    map_memory.zoom_in().unwrap_or_default();
                }
                if ui
                    .button(" − ")
                    .on_hover_text(tr(ui, "Zoom out", "Отдалить"))
                    .clicked()
                {
                    map_memory.zoom_out().unwrap_or_default();
                }
            });
        });
    egui::Area::new(egui::Id::new(id).with("attribution"))
        .pivot(egui::Align2::RIGHT_BOTTOM)
        .fixed_pos(map_rect.right_bottom())
        .constrain(false)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            ui.set_clip_rect(clip_rect);
            ui.set_max_width(map_rect.width().max(0.0));
            egui::Frame::popup(ui.style())
                .inner_margin(egui::Margin::symmetric(6, 2))
                .show(ui, |ui| {
                    ui.horizontal_wrapped(|ui| {
                        ui.hyperlink_to(
                            egui::RichText::new("© OpenStreetMap contributors").small(),
                            "https://www.openstreetmap.org/copyright",
                        );
                        ui.hyperlink_to(
                            egui::RichText::new("OpenFreeMap").small(),
                            "https://openfreemap.org",
                        );
                        ui.hyperlink_to(
                            egui::RichText::new("© OpenMapTiles").small(),
                            "https://openmaptiles.org",
                        );
                    });
                });
        });
}

/// Renders a page-level heading followed by a separator.
///
/// Use at the top of every page to give a uniform title appearance.
pub(crate) fn page_heading(ui: &mut egui::Ui, title: &str) {
    ui.add_space(2.0);
    ui.heading(title);
    ui.separator();
    ui.add_space(6.0);
}

/// Like `ui.group()`, but the bordered frame fills the available width so its
/// border follows the width of the surrounding panel.
pub(crate) fn group_full_width<R>(
    ui: &mut egui::Ui,
    add_contents: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::group(ui.style())
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            add_contents(ui)
        })
        .inner
}

/// Renders a bold section title inside a `ui.group()` block.
pub(crate) fn section_title(ui: &mut egui::Ui, (english, russian): (&'static str, &'static str)) {
    let title = tr(ui, english, russian);
    ui.label(egui::RichText::new(title).strong().size(13.0));
    ui.add_space(3.0);
}

/// Renders a clickable bold text header for a sortable table column.
///
/// Appends a ▲ or ▼ to the label when this column is the active sort column.
/// Clicking toggles ascending/descending; clicking a new column resets to ascending.
pub(crate) fn sortable_header_text(
    ui: &mut egui::Ui,
    label: &str,
    col_idx: usize,
    sort_column: &mut Option<usize>,
    sort_ascending: &mut bool,
) {
    let arrow = if *sort_column == Some(col_idx) {
        if *sort_ascending { " ▲" } else { " ▼" }
    } else {
        ""
    };
    let text = egui::RichText::new(format!("{label}{arrow}")).strong();
    let resp = ui
        .add(egui::Label::new(text).sense(egui::Sense::click()))
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text(tr_format!(
            ui,
            "Click to sort by {label}. Click again to reverse order.",
            "Сортировать по столбцу «{label}». Повторное нажатие меняет порядок."
        ));
    if resp.clicked() {
        if *sort_column == Some(col_idx) {
            *sort_ascending = !*sort_ascending;
        } else {
            *sort_column = Some(col_idx);
            *sort_ascending = true;
        }
    }
}

/// Formats a duration in seconds as `H:MM:SS` (or `M:SS` when < 1 h).
pub(crate) fn format_duration(seconds: f64) -> String {
    #[expect(
        clippy::cast_possible_truncation,
        clippy::cast_sign_loss,
        reason = "duration is always non-negative and well within u64 range"
    )]
    let total = seconds as u64;
    let h = total / 3600;
    let m = (total % 3600) / 60;
    let s = total % 60;
    if h > 0 {
        format!("{h}:{m:02}:{s:02}")
    } else {
        format!("{m}:{s:02}")
    }
}

#[cfg(test)]
mod tests {
    use super::{dark_map_style, light_map_style, map_position, new_map_tiles};
    use walkers::{Layer, Tiles as _};

    fn relative_luminance(color: &str) -> f64 {
        let hex = color.strip_prefix('#').expect("map colors use hex values");
        let channel = |offset| {
            let value = f64::from(
                u8::from_str_radix(&hex[offset..offset + 2], 16)
                    .expect("map colors use valid hex values"),
            ) / 255.0;
            if value <= 0.04045 {
                value / 12.92
            } else {
                ((value + 0.055) / 1.055).powf(2.4)
            }
        };
        0.2126 * channel(0) + 0.7152 * channel(2) + 0.0722 * channel(4)
    }

    fn contrast_ratio(first: &str, second: &str) -> f64 {
        let (lighter, darker) = {
            let first = relative_luminance(first);
            let second = relative_luminance(second);
            if first > second {
                (first, second)
            } else {
                (second, first)
            }
        };
        (lighter + 0.05) / (darker + 0.05)
    }

    #[test]
    fn maps_use_the_selected_theme() {
        let ctx = egui::Context::default();
        ctx.set_visuals(egui::Visuals::light());
        let light_attribution = new_map_tiles(&ctx).attribution().text;
        assert!(light_attribution.contains("OpenFreeMap"));
        ctx.set_visuals(egui::Visuals::dark());
        assert_eq!(new_map_tiles(&ctx).attribution().text, light_attribution);
        assert!(!dark_map_style().layers.is_empty());
        assert!(!light_map_style().layers.is_empty());
    }

    #[test]
    fn both_themes_keep_map_labels_sparse() {
        for style in [dark_map_style(), light_map_style()] {
            let symbols = style
                .layers
                .iter()
                .filter(|layer| matches!(layer, Layer::Symbol { .. }));
            assert_eq!(symbols.count(), 4);
            assert!(style.layers.iter().all(|layer| match layer {
                Layer::Symbol { source_layer, .. } => {
                    matches!(source_layer, walkers::SourceLayer::One(name) if name == "place")
                }
                _ => true,
            }));
        }
    }

    #[test]
    fn both_themes_keep_roads_distinct_from_the_background() {
        for style in [dark_map_style(), light_map_style()] {
            let background = style
                .layers
                .iter()
                .find_map(|layer| match layer {
                    Layer::Background { paint } => {
                        let color = paint.background_color.as_ref()?;
                        color.0.as_str()
                    }
                    _ => None,
                })
                .expect("map style has a background color");
            let road_colors: Vec<_> = style
                .layers
                .iter()
                .filter_map(|layer| match layer {
                    Layer::Line {
                        source_layer: walkers::SourceLayer::One(name),
                        paint,
                        ..
                    } if name == "transportation" => {
                        let color = paint.line_color.as_ref()?;
                        color.0.as_str()
                    }
                    _ => None,
                })
                .collect();

            assert!(!road_colors.is_empty());
            assert!(
                road_colors
                    .iter()
                    .all(|color| contrast_ratio(background, color) >= 2.5)
            );
        }
    }

    #[test]
    fn marker_position_requires_valid_coordinates() {
        assert_eq!(map_position(" 0 ", "0"), Some(walkers::lat_lon(0.0, 0.0)));
        assert!(map_position("", "1").is_none());
        assert!(map_position("NaN", "1").is_none());
        assert!(map_position("91", "1").is_none());
        assert!(map_position("1", "181").is_none());
    }
}
