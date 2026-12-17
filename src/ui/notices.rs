//! Status-bar notices: a pure model built from app state, inline rendering with
//! overflow, the all-notices list, and the app-update install confirmation.

use eframe::egui;
use std::time::Instant;

use crate::app::{AppStatus, Language, MyApp, UiError};
use crate::ui::language::tr_format;
use crate::ui::widgets::app_window;
use crate::updater::{ReadyUpdate, UpdateStatus};

/// Each column shows at most one notice inline so the status bar stays one line
/// high; the rest are listed in the "+N more" flyout.
pub(crate) const MAX_INLINE_PER_COLUMN: usize = 1;

/// Identifies a notice. Each state of the app maps to one key, so a key is
/// shown at most once and can be tested directly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) enum NoticeKey {
    RinexStale,
    RinexRefreshWait,
    RinexDownload,
    RinexAnalysis,
    MapStale,
    MapDownload,
    AppUpdateAvailable,
    AppUpdateDownload,
    AppUpdateReady,
    AppUpdateError,
    ErrorPortable,
    ErrorLocation,
    ErrorRinex,
    ErrorMap,
    ErrorRouteImport,
    ErrorRoute,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Column {
    Left,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) enum Severity {
    Info,
    Warning,
    Error,
}

/// Amber that stays readable on light backgrounds; gold is used on dark ones.
pub(crate) fn warning_color(dark_mode: bool) -> egui::Color32 {
    if dark_mode {
        egui::Color32::GOLD
    } else {
        egui::Color32::from_rgb(150, 90, 0)
    }
}

impl Severity {
    /// Text colour for the notice; `None` keeps the default text colour.
    fn color(self, dark_mode: bool) -> Option<egui::Color32> {
        match self {
            Self::Info => None,
            Self::Warning => Some(warning_color(dark_mode)),
            Self::Error => Some(egui::Color32::RED),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum NoticeAction {
    UpdateRinex,
    UpdateMap,
    DownloadAppUpdate,
    DismissAppUpdate(String),
    RequestAppUpdateInstall,
}

#[derive(Clone, Debug)]
pub(crate) struct NoticeButton {
    pub(crate) action: NoticeAction,
    pub(crate) label: &'static str,
    pub(crate) enabled: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct Notice {
    pub(crate) key: NoticeKey,
    pub(crate) column: Column,
    pub(crate) severity: Severity,
    /// Background work in progress; always shown inline and ranked first.
    pub(crate) working: bool,
    pub(crate) text: String,
    pub(crate) fraction: Option<f32>,
    pub(crate) buttons: Vec<NoticeButton>,
}

impl Notice {
    fn new(key: NoticeKey, column: Column, severity: Severity, text: String) -> Self {
        Self {
            key,
            column,
            severity,
            working: false,
            text,
            fraction: None,
            buttons: Vec::new(),
        }
    }

    fn working(mut self, fraction: Option<f32>) -> Self {
        self.working = true;
        self.fraction = fraction;
        self
    }

    fn button(mut self, action: NoticeAction, label: &'static str, enabled: bool) -> Self {
        self.buttons.push(NoticeButton {
            action,
            label,
            enabled,
        });
        self
    }

    /// Lower ranks are shown first: working, then errors, warnings, info.
    fn rank(&self) -> u8 {
        match (self.working, self.severity) {
            (true, _) => 0,
            (false, Severity::Error) => 1,
            (false, Severity::Warning) => 2,
            (false, Severity::Info) => 3,
        }
    }
}

pub(crate) fn simulation_running(app: &MyApp) -> bool {
    app.sim_thread.is_some()
        || app.sim_static_thread.is_some()
        || app.sim_interactive_thread.is_some()
}

/// The RINEX advisory with its Update button, or `None` when RINEX is current
/// or a download/analysis is already running.
fn rinex_advisory(app: &MyApp, lang: Language, sim_running: bool) -> Option<Notice> {
    if app.sim_rinex_stale != Some(true)
        || app.sim_rinex_download.is_some()
        || app.sim_rinex_analysis.is_some()
    {
        // While a download or analysis runs, its working notice is the only
        // RINEX message, so the advisory is hidden to avoid two prompts.
        return None;
    }
    let busy = app.rinex_busy();
    let label = if busy {
        lang.text("Updating…", "Обновление…")
    } else {
        lang.text("Update", "Обновить")
    };
    let enabled = !sim_running && !busy;
    // A download that succeeded but is still stale: the server has nothing
    // newer yet, so say so instead of asking for the same update again.
    let notice = if app.rinex_refresh_pending(Instant::now()) {
        Notice::new(
            NoticeKey::RinexRefreshWait,
            Column::Right,
            Severity::Info,
            lang.text(
                "RINEX downloaded; server has no newer data yet",
                "Файл RINEX загружен. Более свежих данных пока нет",
            )
            .to_owned(),
        )
    } else {
        Notice::new(
            NoticeKey::RinexStale,
            Column::Right,
            Severity::Warning,
            lang.text(
                "RINEX data is missing or out of date",
                "Данные RINEX отсутствуют или устарели",
            )
            .to_owned(),
        )
    };
    Some(notice.button(NoticeAction::UpdateRinex, label, enabled))
}

/// Builds a left-column error notice. `prefix` is an (English, Russian) label
/// such as `("RINEX: ", "RINEX: ")`; pass `("", "")` for no prefix.
fn error_notice(key: NoticeKey, prefix: (&str, &str), error: &UiError, lang: Language) -> Notice {
    let text = format!("{}{}", lang.text(prefix.0, prefix.1), error.text(lang));
    Notice::new(key, Column::Left, Severity::Error, text)
}

/// Left-column error notices for every failed subsystem, in a fixed order.
fn error_notices(app: &MyApp, lang: Language) -> Vec<Notice> {
    let errors = [
        (
            app.portable_error.as_ref(),
            NoticeKey::ErrorPortable,
            ("", ""),
        ),
        (
            app.location_error.as_ref(),
            NoticeKey::ErrorLocation,
            ("", ""),
        ),
        (
            app.sim_rinex_dl_error.as_ref(),
            NoticeKey::ErrorRinex,
            ("RINEX: ", "RINEX: "),
        ),
        (
            app.map_error.as_ref(),
            NoticeKey::ErrorMap,
            ("Map: ", "Карта: "),
        ),
        (
            app.draw_route_status.as_ref(),
            NoticeKey::ErrorRouteImport,
            ("Route import: ", "Импорт маршрута: "),
        ),
        (
            match &app.status {
                AppStatus::Error(error) => Some(error),
                _ => None,
            },
            NoticeKey::ErrorRoute,
            ("Route: ", "Маршрут: "),
        ),
    ];
    errors
        .into_iter()
        .filter_map(|(error, key, prefix)| Some(error_notice(key, prefix, error?, lang)))
        .collect()
}

/// Builds every notice that applies to the current app state, in no particular order.
pub(crate) fn collect_notices(app: &MyApp, lang: Language, sim_running: bool) -> Vec<Notice> {
    let mut notices = error_notices(app, lang);
    notices.extend(rinex_advisory(app, lang, sim_running));
    if app.sim_rinex_download.is_some() {
        let text = if app.sim_rinex_progress.is_some() {
            lang.text("Downloading RINEX:", "Загрузка RINEX:")
        } else {
            lang.text("Downloading RINEX…", "Загрузка RINEX…")
        };
        notices.push(
            Notice::new(
                NoticeKey::RinexDownload,
                Column::Right,
                Severity::Info,
                text.to_owned(),
            )
            .working(app.sim_rinex_progress),
        );
    } else if app.sim_rinex_analysis.is_some() {
        notices.push(
            Notice::new(
                NoticeKey::RinexAnalysis,
                Column::Right,
                Severity::Info,
                lang.text("Analyzing navigation data…", "Анализ навигационных данных…")
                    .to_owned(),
            )
            .working(None),
        );
    }

    if app.map_stale && app.map_download.is_none() {
        notices.push(
            Notice::new(
                NoticeKey::MapStale,
                Column::Right,
                Severity::Warning,
                lang.text(
                    "Offline map is over 6 months old",
                    "Офлайн-карта не обновлялась более 6 месяцев",
                )
                .to_owned(),
            )
            .button(
                NoticeAction::UpdateMap,
                lang.text("Update map", "Обновить карту"),
                true,
            ),
        );
    }
    if app.map_download.is_some() {
        let text = if app.map_progress.is_some() {
            lang.text("Downloading offline map:", "Загрузка офлайн-карты:")
        } else {
            lang.text("Downloading offline map…", "Загрузка офлайн-карты…")
        };
        notices.push(
            Notice::new(
                NoticeKey::MapDownload,
                Column::Right,
                Severity::Info,
                text.to_owned(),
            )
            .working(app.map_progress),
        );
    }

    if let Some(notice) = app_update_notice(&app.update_state.status, app, lang, sim_running) {
        notices.push(notice);
    }
    notices
}

fn app_update_notice(
    status: &UpdateStatus,
    app: &MyApp,
    lang: Language,
    sim_running: bool,
) -> Option<Notice> {
    match status {
        UpdateStatus::Available(release) => {
            if app.dismissed_update_tag.as_deref() == Some(release.tag.as_str()) {
                return None;
            }
            Some(
                Notice::new(
                    NoticeKey::AppUpdateAvailable,
                    Column::Right,
                    Severity::Info,
                    lang.text(
                        &format!("Version {} available", release.tag),
                        &format!("Доступна версия {}", release.tag),
                    )
                    .to_owned(),
                )
                .button(
                    NoticeAction::DownloadAppUpdate,
                    lang.text("Download update", "Скачать обновление"),
                    true,
                )
                .button(
                    NoticeAction::DismissAppUpdate(release.tag.clone()),
                    lang.text("Dismiss", "Скрыть"),
                    true,
                ),
            )
        }
        UpdateStatus::Downloading {
            release,
            downloaded,
            total,
        } => {
            let fraction =
                total.map(|total| (*downloaded as f32 / total.max(1) as f32).clamp(0.0, 1.0));
            let tag = &release.tag;
            let text = match (lang, fraction.is_some()) {
                (Language::English, true) => format!("Downloading {tag}:"),
                (Language::English, false) => format!("Downloading {tag}…"),
                (_, true) => format!("Загрузка обновления {tag}:"),
                (_, false) => format!("Загрузка обновления {tag}…"),
            };
            Some(
                Notice::new(
                    NoticeKey::AppUpdateDownload,
                    Column::Right,
                    Severity::Info,
                    text,
                )
                .working(fraction),
            )
        }
        UpdateStatus::Ready(update) => Some(ready_notice(update, lang, sim_running)),
        UpdateStatus::Error(detail) => {
            let error = UiError::diagnostic(detail.clone(), "Ошибка обновления");
            Some(Notice::new(
                NoticeKey::AppUpdateError,
                Column::Left,
                Severity::Error,
                error.text(lang).to_owned(),
            ))
        }
        UpdateStatus::Idle | UpdateStatus::Checking | UpdateStatus::UpToDate => None,
    }
}

fn ready_notice(update: &ReadyUpdate, lang: Language, sim_running: bool) -> Notice {
    Notice::new(
        NoticeKey::AppUpdateReady,
        Column::Right,
        Severity::Info,
        lang.text(
            &format!("Update {} is ready to install.", update.release.tag),
            &format!("Обновление {} готово к установке.", update.release.tag),
        )
        .to_owned(),
    )
    .button(
        NoticeAction::RequestAppUpdateInstall,
        lang.text("Restart to install", "Перезапустить и установить"),
        !sim_running,
    )
}

/// Returns the highest-ranked notice of a column (errors and working notices
/// rank first); the rest are hidden behind the "+N more" flyout.
pub(crate) fn inline_notices(notices: &[Notice], column: Column) -> Vec<&Notice> {
    let mut column_notices: Vec<&Notice> = notices
        .iter()
        .filter(|notice| notice.column == column)
        .collect();
    column_notices.sort_by_key(|notice| notice.rank());
    column_notices.truncate(MAX_INLINE_PER_COLUMN);
    column_notices
}

/// Number of notices that are not drawn inline in any column.
pub(crate) fn hidden_count(notices: &[Notice]) -> usize {
    let inline = [Column::Left, Column::Right]
        .into_iter()
        .map(|column| inline_notices(notices, column).len())
        .sum::<usize>();
    notices.len().saturating_sub(inline)
}

pub(crate) fn show_notice(ui: &mut egui::Ui, notice: &Notice, actions: &mut Vec<NoticeAction>) {
    // `ui.horizontal` inherits a right-to-left parent, which places the first-added widget
    // rightmost. Add the parts in reverse there so text still reads first, then bar, then buttons.
    let right_to_left = ui.layout().prefer_right_to_left();
    ui.push_id(notice.key, |ui| {
        ui.horizontal(|ui| {
            // Slot 0 is the text, slot 1 the optional progress bar, the rest are buttons.
            let mut slots: Vec<usize> = (0..notice.buttons.len() + 2).collect();
            if right_to_left {
                slots.reverse();
            }
            for slot in slots {
                match slot {
                    0 => {
                        // The status bar is one line per notice: truncate long text and keep the
                        // full message in the tooltip (and in the "+N more" flyout).
                        let mut text = egui::RichText::new(notice.text.as_str());
                        if let Some(color) = notice.severity.color(ui.visuals().dark_mode) {
                            text = text.color(color);
                        }
                        ui.add(egui::Label::new(text).truncate())
                            .on_hover_text(notice.text.as_str());
                    }
                    1 => {
                        if let Some(fraction) = notice.fraction {
                            ui.add(
                                egui::ProgressBar::new(fraction)
                                    .desired_width(100.0)
                                    .show_percentage(),
                            );
                        }
                    }
                    _ => {
                        if let Some(button) = notice.buttons.get(slot - 2)
                            && ui
                                .add_enabled(button.enabled, egui::Button::new(button.label))
                                .clicked()
                        {
                            actions.push(button.action.clone());
                        }
                    }
                }
            }
        });
    });
}

/// Draws a column's inline notice (at most one, see `inline_notices`).
pub(crate) fn show_column(ui: &mut egui::Ui, notices: &[&Notice], actions: &mut Vec<NoticeAction>) {
    for notice in notices {
        show_notice(ui, notice, actions);
    }
}

pub(crate) fn apply_action(app: &mut MyApp, action: NoticeAction) {
    match action {
        NoticeAction::UpdateRinex => app.update_rinex(),
        NoticeAction::UpdateMap => app.download_offline_map(true, false),
        NoticeAction::DownloadAppUpdate => app.update_state.start_download(),
        NoticeAction::DismissAppUpdate(tag) => app.dismissed_update_tag = Some(tag),
        NoticeAction::RequestAppUpdateInstall => app.update_install_confirm = true,
    }
}

/// Draws the "+N more" button and, while open, a flyout listing every notice above it.
/// The button sits at the bar's right edge, so the flyout opens upward and aligns to it.
pub(crate) fn show_more_button(
    ui: &mut egui::Ui,
    hidden: usize,
    notices: &[Notice],
    actions: &mut Vec<NoticeAction>,
) {
    let label = tr_format!(ui, "+{} more", "Ещё {}", hidden);
    let response = ui.button(label);
    egui::Popup::menu(&response)
        .align(egui::RectAlign::TOP_END)
        .align_alternatives(&[egui::RectAlign::TOP_START])
        .show(|ui| {
            ui.set_max_width(480.0);
            for notice in notices {
                ui.horizontal_wrapped(|ui| show_notice(ui, notice, actions));
            }
        });
}

/// Confirms before restarting into a downloaded update, since that closes the app.
pub(crate) fn show_install_confirm(app: &mut MyApp, ctx: &egui::Context, lang: Language) {
    if !app.update_install_confirm {
        return;
    }
    let running = simulation_running(app);
    let mut open = true;
    let mut install = false;
    let mut cancel = false;
    app_window(lang.text("Install update", "Установка обновления"))
        .id(egui::Id::new("install_update_confirm"))
        .open(&mut open)
        .show(ctx, |ui| {
            ui.label(lang.text(
                "The app will close and restart with the new version.",
                "Программа закроется и перезапустится с новой версией.",
            ));
            if running {
                ui.colored_label(
                    warning_color(ctx.global_style().visuals.dark_mode),
                    lang.text(
                        "Stop the running simulation before installing.",
                        "Остановите запущенную симуляцию перед установкой.",
                    ),
                );
            }
            ui.horizontal(|ui| {
                if ui
                    .add_enabled(
                        !running,
                        egui::Button::new(lang.text("Install", "Установить")),
                    )
                    .clicked()
                {
                    install = true;
                }
                if ui.button(lang.text("Cancel", "Отмена")).clicked() {
                    cancel = true;
                }
            });
        });
    if install {
        match app.update_state.launch_installer(lang) {
            Ok(()) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            Err(error) => app.update_state.status = UpdateStatus::Error(error),
        }
        app.update_install_confirm = false;
    } else if cancel || !open {
        app.update_install_confirm = false;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ui::fonts::{run_test_ui, test_context};
    use crate::updater::ReleaseInfo;
    use std::sync::mpsc;

    fn app_with_status(status: UpdateStatus) -> MyApp {
        let mut app = MyApp::default();
        app.update_state.status = status;
        app
    }

    fn keys(notices: &[Notice]) -> Vec<NoticeKey> {
        notices.iter().map(|notice| notice.key).collect()
    }

    fn keys_of(notices: &[&Notice]) -> Vec<NoticeKey> {
        notices.iter().map(|notice| notice.key).collect()
    }

    fn at<T>(items: &[T], index: usize) -> &T {
        items
            .get(index)
            .unwrap_or_else(|| panic!("missing item at index {index}"))
    }

    #[test]
    fn available_update_offers_download_and_dismiss_until_dismissed() {
        let release = ReleaseInfo::for_tests("v9.9.9");
        let mut app = app_with_status(UpdateStatus::Available(release));
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(keys(&notices), [NoticeKey::AppUpdateAvailable]);
        assert_eq!(at(&notices, 0).buttons.len(), 2);

        app.dismissed_update_tag = Some("v9.9.9".to_owned());
        assert!(collect_notices(&app, Language::English, false).is_empty());

        app.dismissed_update_tag = Some("v9.9.8".to_owned());
        assert_eq!(collect_notices(&app, Language::English, false).len(), 1);
    }

    #[test]
    fn ready_update_install_waits_for_simulation_to_stop() {
        let release = ReleaseInfo::for_tests("v9.9.9");
        let app = app_with_status(UpdateStatus::Ready(ReadyUpdate::for_tests(release)));
        let idle = collect_notices(&app, Language::English, false);
        assert!(at(&at(&idle, 0).buttons, 0).enabled);
        let running = collect_notices(&app, Language::English, true);
        assert!(!at(&at(&running, 0).buttons, 0).enabled);
    }

    #[test]
    fn rinex_download_shows_one_message_without_stale_advisory() {
        let (_tx, rx) = mpsc::channel();
        let mut app = app_with_status(UpdateStatus::Idle);
        app.sim_rinex_stale = Some(true);
        app.sim_rinex_download = Some(rx);
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(keys(&notices), [NoticeKey::RinexDownload]);
    }

    #[test]
    fn stale_rinex_after_successful_download_shows_wait_not_update_prompt() {
        let mut app = app_with_status(UpdateStatus::Idle);
        app.sim_rinex_stale = Some(true);
        app.sim_rinex_last_download = Some(Instant::now());
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(keys(&notices), [NoticeKey::RinexRefreshWait]);
        assert!(at(&at(&notices, 0).buttons, 0).enabled);

        app.sim_rinex_dl_error = Some(UiError::new("download failed", "ошибка загрузки"));
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(
            keys(&notices),
            [NoticeKey::ErrorRinex, NoticeKey::RinexStale]
        );
    }

    #[test]
    fn stale_offline_map_offers_update_until_download_starts() {
        let (_tx, rx) = mpsc::channel();
        let mut app = app_with_status(UpdateStatus::Idle);
        app.map_stale = true;
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(keys(&notices), [NoticeKey::MapStale]);
        assert!(at(&at(&notices, 0).buttons, 0).enabled);

        app.map_download = Some(rx);
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(keys(&notices), [NoticeKey::MapDownload]);
    }

    #[test]
    fn update_error_is_an_inline_left_column_error() {
        let app = app_with_status(UpdateStatus::Error("network down".to_owned()));
        let notices = collect_notices(&app, Language::English, false);
        let notice = at(&notices, 0);
        assert_eq!(notice.column, Column::Left);
        assert_eq!(notice.severity, Severity::Error);
        assert!(notice.text.contains("network down"));
    }

    #[test]
    fn every_error_source_is_one_inline_left_column_error() {
        let mut app = app_with_status(UpdateStatus::Error("network down".to_owned()));
        let error = || UiError::new("failed", "ошибка");
        app.portable_error = Some(error());
        app.location_error = Some(error());
        app.sim_rinex_dl_error = Some(error());
        app.map_error = Some(error());
        app.draw_route_status = Some(error());
        app.status = AppStatus::Error(error());
        let notices = collect_notices(&app, Language::English, false);
        assert_eq!(
            keys(&notices),
            [
                NoticeKey::ErrorPortable,
                NoticeKey::ErrorLocation,
                NoticeKey::ErrorRinex,
                NoticeKey::ErrorMap,
                NoticeKey::ErrorRouteImport,
                NoticeKey::ErrorRoute,
                NoticeKey::AppUpdateError,
            ]
        );
        assert!(
            notices
                .iter()
                .all(|notice| notice.column == Column::Left && notice.severity == Severity::Error)
        );
        assert_eq!(inline_notices(&notices, Column::Left).len(), 1);
        assert_eq!(hidden_count(&notices), notices.len() - 1);
        assert_eq!(at(&notices, 2).text, "RINEX: failed");
        assert_eq!(at(&notices, 5).text, "Route: failed");
    }

    #[test]
    fn error_notices_rank_before_advisories_in_their_column() {
        let mut app = app_with_status(UpdateStatus::Idle);
        app.sim_rinex_stale = Some(true);
        app.map_error = Some(UiError::new("failed", "ошибка"));
        let notices = collect_notices(&app, Language::English, false);
        let left = inline_notices(&notices, Column::Left);
        let right = inline_notices(&notices, Column::Right);
        assert_eq!(keys_of(&left), [NoticeKey::ErrorMap]);
        assert_eq!(keys_of(&right), [NoticeKey::RinexStale]);
    }

    #[test]
    fn overflow_shows_one_notice_per_column_and_counts_the_rest() {
        let advisory = |key| Notice::new(key, Column::Right, Severity::Warning, String::new());
        let working = Notice::new(
            NoticeKey::RinexAnalysis,
            Column::Right,
            Severity::Info,
            String::new(),
        )
        .working(None);
        let error = Notice::new(
            NoticeKey::AppUpdateError,
            Column::Right,
            Severity::Error,
            String::new(),
        );
        let notices = vec![
            advisory(NoticeKey::RinexStale),
            advisory(NoticeKey::MapStale),
            advisory(NoticeKey::RinexStale),
            working,
            error,
        ];
        let inline = inline_notices(&notices, Column::Right);
        // Working notices rank first, so the status bar keeps just that one line.
        assert_eq!(inline.len(), MAX_INLINE_PER_COLUMN);
        assert!(at(&inline, 0).working);
        assert_eq!(hidden_count(&notices), notices.len() - 1);
    }

    #[test]
    fn every_notice_type_renders_without_panicking() {
        let release = ReleaseInfo::for_tests("v9.9.9");
        let mut app = app_with_status(UpdateStatus::Downloading {
            release,
            downloaded: 50,
            total: Some(100),
        });
        app.sim_rinex_stale = Some(true);
        let notices = collect_notices(&app, Language::Russian, false);
        assert_eq!(
            keys(&notices),
            [NoticeKey::RinexStale, NoticeKey::AppUpdateDownload]
        );
        let ctx = test_context();
        let output = run_test_ui(&ctx, egui::RawInput::default(), |ui| {
            let mut actions = Vec::new();
            for notice in &notices {
                show_notice(ui, notice, &mut actions);
            }
        });

        let text = format!("{:?}", output.shapes);
        assert!(text.contains("Данные RINEX"));
        assert!(text.contains("Загрузка обновления v9.9.9:"));
    }
}
