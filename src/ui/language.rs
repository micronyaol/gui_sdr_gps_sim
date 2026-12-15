//! Application language and helpers for translating UI text at render time.

use std::borrow::Cow;

use eframe::egui;

use crate::app::Language;

fn language_id() -> egui::Id {
    egui::Id::new("application_language")
}

pub(super) fn set_language(ctx: &egui::Context, language: Language) {
    ctx.data_mut(|data| data.insert_temp(language_id(), language));
}

pub(crate) fn language(ui: &egui::Ui) -> Language {
    ui.data(|data| data.get_temp(language_id()).unwrap_or_default())
}

pub(crate) fn tr(ui: &egui::Ui, english: &'static str, russian: &'static str) -> &'static str {
    language(ui).text(english, russian)
}

pub(crate) fn diagnostic_text<'a>(
    ui: &egui::Ui,
    detail: &'a str,
    russian_context: &str,
) -> Cow<'a, str> {
    match language(ui) {
        Language::English => Cow::Borrowed(detail),
        Language::Russian => Cow::Owned(format!("{russian_context}: {detail}")),
    }
}

macro_rules! tr_format {
    ($ui:expr, $english:literal, $russian:literal $(, $argument:expr)* $(,)?) => {
        match $crate::ui::language::language($ui) {
            $crate::app::Language::English => format!($english $(, $argument)*),
            $crate::app::Language::Russian => format!($russian $(, $argument)*),
        }
    };
}

pub(crate) use tr_format;

pub(super) fn point_count(ui: &egui::Ui, count: usize, loaded: bool) -> String {
    match language(ui) {
        Language::English => {
            let noun = if count == 1 { "point" } else { "points" };
            let suffix = if loaded { " loaded" } else { "" };
            format!("{count} {noun}{suffix}")
        }

        Language::Russian => {
            let noun = match (count % 10, count % 100) {
                (_, 11..=14) => "точек",
                (1, _) => "точка",
                (2..=4, _) => "точки",
                _ => "точек",
            };
            let prefix = if loaded { "Загружено: " } else { "" };
            format!("{prefix}{count} {noun}")
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Language, egui, point_count, set_language};
    use crate::ui::fonts::run_test_ui;
    use crate::{MyApp, ui::sim::show_sdr_gps_header};

    #[test]
    fn the_simulator_header_switches_languages_without_restarting() {
        let context = crate::ui::fonts::test_context();
        let mut app = MyApp::default();
        for (language, title) in [
            (Language::English, "GPS L1 C/A Simulator"),
            (Language::Russian, "Симулятор GPS L1 C/A"),
            (Language::English, "GPS L1 C/A Simulator"),
        ] {
            set_language(&context, language);
            let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    assert!(
                        ui.fonts_mut(|fonts| fonts.has_glyphs(&egui::FontId::default(), title))
                    );
                    show_sdr_gps_header(&mut app, ui);
                });
            });
            assert!(output.shapes.iter().any(|shape| {
                matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text() == title)
            }));
        }
    }

    #[test]
    fn russian_point_counts_use_the_correct_plural_forms() {
        let context = crate::ui::fonts::test_context();
        set_language(&context, Language::Russian);
        let _output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                assert_eq!(point_count(ui, 0, false), "0 точек");
                assert_eq!(point_count(ui, 21, false), "21 точка");
                assert_eq!(point_count(ui, 24, true), "Загружено: 24 точки");
                assert_eq!(point_count(ui, 114, true), "Загружено: 114 точек");
            });
        });
    }

    #[test]
    fn update_error_keeps_its_detail_when_displayed_in_russian() {
        let context = crate::ui::fonts::test_context();
        set_language(&context, Language::Russian);
        let mut app = MyApp::default();
        app.update_state.status =
            crate::updater::UpdateStatus::Error("Connection timed out".to_owned());
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                crate::updater::show_update_controls(&mut app, ui);
            });
        });
        assert!(output.shapes.iter().any(|shape| {
            matches!(&shape.shape, egui::Shape::Text(text)
                if text.galley.text() == "Ошибка обновления: Connection timed out")
        }));
    }
}
