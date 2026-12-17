//! SDR GPS simulator page and its four tabs.

use eframe::egui;
use std::sync::atomic::Ordering;

use crate::app::{MyApp, SimTab};
use crate::gps_sim::Constellation;
use crate::simulator::{SimOutputType, SimState, SimStatus};
use crate::ui::language::{tr, tr_format};
use crate::ui::sim::dynamic::show_sim_dynamic_tab;
use crate::ui::sim::fixed::show_sim_static_tab;
use crate::ui::sim::interactive::show_sim_interactive_tab;
use crate::ui::sim::settings::show_sim_settings_tab;

pub(crate) mod dynamic;
pub(crate) mod fixed;
pub(crate) mod interactive;
pub(crate) mod settings;

#[derive(Clone, Copy)]
enum TransportIcon {
    Play,
    Pause,
    Stop,
}

impl TransportIcon {
    fn button<'a>(&self, ui: &egui::Ui, text: impl Into<egui::WidgetText>) -> egui::Button<'a> {
        let (uri, svg): (_, &'static [u8]) = match self {
            Self::Play => (
                "bytes://transport-play.svg",
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><path fill="white" d="M2 1L11 6 2 11Z"/></svg>"#,
            ),
            Self::Pause => (
                "bytes://transport-pause.svg",
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><path fill="white" d="M2 1H5V11H2ZM7 1H10V11H7Z"/></svg>"#,
            ),
            Self::Stop => (
                "bytes://transport-stop.svg",
                br#"<svg xmlns="http://www.w3.org/2000/svg" width="12" height="12"><rect fill="white" x="2" y="2" width="8" height="8"/></svg>"#,
            ),
        };
        let image = egui::Image::from_bytes(uri, svg)
            .fit_to_exact_size(egui::Vec2::splat(12.0))
            .tint(ui.visuals().text_color());
        egui::Button::image_and_text(image, text)
    }
}

/// Fixed header for the GPS simulator page: title plus Start/Stop buttons.
///
/// Rendered in a top panel outside the page scroll area so it stays visible.
pub(crate) fn show_sdr_gps_header(app: &mut MyApp, ui: &mut egui::Ui) {
    if app.sim_tab != SimTab::Settings {
        app.sim_last_mode = app.sim_tab;
    }
    let mode = app.sim_last_mode;
    let (start, help) = match mode {
        SimTab::Static => (
            tr(ui, "Start Static", "Запустить статический режим"),
            tr(
                ui,
                "Start the Static simulation mode.",
                "Запустить симуляцию неподвижного приёмника.",
            ),
        ),
        SimTab::Interactive => (
            tr(ui, "Start Interactive", "Запустить интерактивный режим"),
            tr(
                ui,
                "Start the Interactive simulation mode.",
                "Запустить симуляцию с ручным управлением.",
            ),
        ),
        SimTab::Settings | SimTab::Dynamic => (
            tr(ui, "Start Dynamic", "Запустить по маршруту"),
            tr(
                ui,
                "Start the Dynamic simulation mode.",
                "Запустить симуляцию движения по маршруту.",
            ),
        ),
    };
    ui.add_space(2.0);
    ui.horizontal(|ui| {
        ui.heading(tr(ui, "GPS L1 C/A Simulator", "Симулятор GPS L1 C/A"));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let running = app.sim_thread.is_some()
                || app.sim_static_thread.is_some()
                || app.sim_interactive_thread.is_some();
            if ui
                .add_enabled(
                    running,
                    TransportIcon::Stop.button(ui, tr(ui, "Stop", "Стоп")),
                )
                .on_hover_text(tr(
                    ui,
                    "Stop all running simulations.",
                    "Остановить все запущенные симуляции.",
                ))
                .clicked()
            {
                app.sim_stop_flag.store(true, Ordering::Relaxed);
                app.sim_static_stop_flag.store(true, Ordering::Relaxed);
                app.sim_interactive_stop_flag.store(true, Ordering::Relaxed);
            }

            let ready = simulation_ready(app, mode);
            if ui
                .add_enabled(ready, TransportIcon::Play.button(ui, start))
                .on_hover_text(
                    if app.sim_output_type == SimOutputType::HackRf
                        && app.hackrf_check.scan_rx.is_some()
                    {
                        tr(
                            ui,
                            "Wait for the HackRF device check to finish.",
                            "Дождитесь завершения проверки HackRF.",
                        )
                    } else {
                        help
                    },
                )
                .clicked()
            {
                if app.sim_output_type == SimOutputType::HackRf {
                    ui.ctx().data_mut(|data| {
                        data.insert_temp(egui::Id::new("rf_start_confirmation_open"), true);
                    });
                } else {
                    start_simulation(app, mode);
                }
            }
        });
    });
    show_rf_confirmation(app, ui.ctx(), mode);
    ui.add_space(2.0);
    show_sim_tabs(app, ui);
    ui.separator();
}

fn simulation_ready(app: &MyApp, mode: SimTab) -> bool {
    let rinex_ready = app.sim_rinex_path.is_some()
        && app.sim_rinex_download.is_none()
        && app.sim_rinex_analysis.is_none();
    let coords_ready =
        |lat: &str, lon: &str, alt: &str| crate::app::parse_sim_location(lat, lon, alt).is_some();
    rinex_ready
        && match mode {
            SimTab::Dynamic => app.sim_motion_path.is_some() && app.sim_thread.is_none(),
            SimTab::Static => {
                app.sim_static_thread.is_none()
                    && coords_ready(
                        &app.sim_static_lat,
                        &app.sim_static_lon,
                        &app.sim_static_alt,
                    )
            }
            SimTab::Interactive => {
                app.sim_interactive_thread.is_none()
                    && coords_ready(
                        &app.sim_interactive_lat,
                        &app.sim_interactive_lon,
                        &app.sim_interactive_alt,
                    )
            }
            SimTab::Settings => false,
        }
        && !(app.sim_output_type == SimOutputType::HackRf && app.hackrf_check.scan_rx.is_some())
}

fn start_simulation(app: &mut MyApp, mode: SimTab) {
    match mode {
        SimTab::Dynamic => app.start_simulation(),
        SimTab::Static => app.start_static_simulation(),
        SimTab::Interactive => app.start_interactive_simulation(),
        SimTab::Settings => {}
    }
}

fn show_rf_confirmation(app: &mut MyApp, ctx: &egui::Context, mode: SimTab) {
    let id = egui::Id::new("rf_start_confirmation_open");
    let mut open = ctx.data(|data| data.get_temp::<bool>(id).unwrap_or_default());
    if !open {
        return;
    }

    let mut confirmed = false;
    let mut cancelled = false;
    crate::ui::widgets::app_window(
        app.language
            .text("Confirm RF output", "Подтвердите передачу"),
    )
    .id(id.with("window"))
    .open(&mut open)
    .resizable(false)
    .show(ctx, |ui| {
        ui.label(tr(
            ui,
            "Starting this simulation will transmit RF through the HackRF.",
            "Запуск симуляции включит передачу радиосигнала через HackRF.",
        ));
        ui.label(tr_format!(
            ui,
            "Centre frequency: {:.3} MHz · TX gain: {} dB · RF amplifier: {}",
            "Центральная частота: {:.3} МГц · усиление TX: {} дБ · ВЧ-усилитель: {}",
            app.sim_center_freq as f64 / 1_000_000.0,
            app.sim_txvga_gain,
            if app.sim_amp_enable {
                tr(ui, "on", "включён")
            } else {
                tr(ui, "off", "выключен")
            },
        ));
        ui.horizontal(|ui| {
            if ui.button(tr(ui, "Cancel", "Отмена")).clicked() {
                cancelled = true;
            }
            if ui
                .button(tr(ui, "Start RF output", "Начать передачу"))
                .clicked()
            {
                confirmed = true;
            }
        });
    });

    if confirmed || cancelled {
        open = false;
    }
    ctx.data_mut(|data| data.insert_temp(id, open));
    if confirmed && app.sim_output_type == SimOutputType::HackRf {
        start_simulation(app, mode);
    }
}

fn show_sim_tabs(app: &mut MyApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.selectable_value(
            &mut app.sim_tab,
            SimTab::Dynamic,
            tr(ui, "Dynamic Mode", "По маршруту"),
        )
        .on_hover_text(tr(
            ui,
            "Simulate a receiver moving along a route loaded from a CSV file.",
            "Приёмник движется по маршруту из файла CSV.",
        ));
        ui.selectable_value(
            &mut app.sim_tab,
            SimTab::Static,
            tr(ui, "Static Mode", "Статический"),
        )
        .on_hover_text(tr(
            ui,
            "Simulate a stationary receiver at a fixed WGS-84 position, looping indefinitely.",
            "Циклическая симуляция неподвижного приёмника в заданной точке WGS-84.",
        ));
        ui.selectable_value(
            &mut app.sim_tab,
            SimTab::Interactive,
            tr(ui, "Interactive Mode", "Интерактивный"),
        )
        .on_hover_text(tr(
            ui,
            "Steer the simulated receiver in real time using keyboard controls \
                 (W/S/A/D/E/Q) — no route file required.",
            "Управление движением приёмника с клавиатуры (W/S/A/D/E/Q) \
                 в реальном времени. Файл маршрута не нужен.",
        ));
        ui.selectable_value(
            &mut app.sim_tab,
            SimTab::Settings,
            tr(ui, "Settings", "Настройки"),
        )
        .on_hover_text(tr(
            ui,
            "Configure simulation parameters and HackRF hardware settings \
                 shared by both Dynamic and Static modes.",
            "Общие параметры симуляции и устройства HackRF.",
        ));
    });
}

/// Renders the satellite status line, per-constellation counts and PRN table.
///
/// Each row is `(prn, constellation, azimuth°, elevation°)`.
pub(crate) fn show_sat_status(ui: &mut egui::Ui, table_id: &str, sats: &[SatRow]) {
    let gps = sats.iter().filter(|s| s.1 == Constellation::Gps).count();
    let gal = sats.len() - gps;
    ui.label(tr_format!(
        ui,
        "Satellites in view: {} (GPS {gps}, Galileo {gal})",
        "Видимые спутники: {} (GPS {gps}, Galileo {gal})",
        sats.len()
    ));
    egui::Grid::new(table_id)
        .striped(true)
        .min_col_width(60.0)
        .show(ui, |ui| {
            ui.label(egui::RichText::new(tr(ui, "Type", "Система")).strong());
            ui.label(egui::RichText::new("PRN").strong());
            ui.label(egui::RichText::new(tr(ui, "Azimuth", "Азимут")).strong());
            ui.label(egui::RichText::new(tr(ui, "Elevation", "Угол места")).strong());
            ui.end_row();
            for &(prn, constellation, az_deg, el_deg) in sats {
                let (name, prefix) = match constellation {
                    Constellation::Gps => ("GPS", 'G'),
                    Constellation::Galileo => ("Galileo", 'E'),
                };
                ui.label(name);
                ui.label(format!("{prefix}{prn:02}"));
                ui.label(format!("{az_deg:.1}°"));
                ui.label(format!("{el_deg:.1}°"));
                ui.end_row();
            }
        });
}

/// Satellite row for [`show_sat_status`]: `(prn, constellation, azimuth°, elevation°)`.
pub(crate) type SatRow = (u8, Constellation, f64, f64);

fn show_status(app: &mut MyApp, ui: &mut egui::Ui, state: &SimState, mode: SimTab, paused: bool) {
    use egui::Color32;

    let (label, color) = match state.status {
        SimStatus::Idle => (tr(ui, "Idle", "Ожидание"), Color32::GRAY),
        SimStatus::Running if paused => (
            tr(ui, "Paused at current position", "Пауза в текущей точке"),
            Color32::GOLD,
        ),
        SimStatus::Running if mode == SimTab::Static => (
            tr(ui, "Running (looping)…", "Выполняется циклически…"),
            Color32::GREEN,
        ),
        SimStatus::Running => (tr(ui, "Running…", "Выполняется…"), Color32::GREEN),
        SimStatus::Done => (tr(ui, "Done", "Завершено"), Color32::LIGHT_BLUE),
        SimStatus::Stopped => (
            tr(ui, "Stopped by user", "Остановлено пользователем"),
            Color32::GOLD,
        ),
        SimStatus::Error => (tr(ui, "Error", "Ошибка"), Color32::RED),
    };
    ui.label(egui::RichText::new(label).color(color));

    if mode == SimTab::Static && state.loop_count > 0 {
        ui.label(tr_format!(
            ui,
            "Loop pass: {}",
            "Проход цикла: {}",
            state.loop_count
        ))
        .on_hover_text(tr(
            ui,
            "Number of completed loop passes since the simulation started.",
            "Число завершённых проходов с начала симуляции.",
        ));
    }

    if let Some(error) = &state.error {
        if let Some(failure) = classify_hackrf_failure(error) {
            let message = match failure {
                HackrfFailure::AccessDenied => tr(
                    ui,
                    "HackRF was detected but USB access was denied.",
                    "HackRF обнаружен, но доступ к USB запрещён.",
                ),
                HackrfFailure::Disconnected => tr(
                    ui,
                    "HackRF USB connection was lost. Reconnect it and rescan; transmission will not restart automatically.",
                    "Связь с HackRF по USB потеряна. Переподключите устройство и выполните поиск; передача не возобновится автоматически.",
                ),
                HackrfFailure::NotDetected => tr(
                    ui,
                    "No HackRF was detected. Check the USB connection and rescan.",
                    "HackRF не обнаружен. Проверьте USB-подключение и выполните поиск.",
                ),
                HackrfFailure::Other => tr(
                    ui,
                    "HackRF operation failed.",
                    "Ошибка при работе с HackRF.",
                ),
            };
            ui.colored_label(Color32::RED, message);
            if failure == HackrfFailure::AccessDenied {
                show_usb_access_guidance(ui);
            }
            if ui
                .small_button(tr(ui, "Rescan", "Повторить поиск"))
                .clicked()
            {
                app.sim_tab = SimTab::Settings;
            }
            ui.collapsing(tr(ui, "Details", "Подробности"), |ui| {
                ui.horizontal(|ui| {
                    ui.label(error);
                    if ui
                        .small_button(tr(ui, "Copy", "Копировать"))
                        .on_hover_text(tr(
                            ui,
                            "Copy error message to clipboard.",
                            "Скопировать сообщение об ошибке.",
                        ))
                        .clicked()
                    {
                        ui.ctx().copy_text(error.clone());
                    }
                });
            });
        } else {
            ui.horizontal(|ui| {
                ui.colored_label(
                    Color32::RED,
                    crate::ui::language::diagnostic_text(ui, error, "Подробности").as_ref(),
                );
                if ui.small_button(tr(ui, "Copy", "Копировать")).clicked() {
                    ui.ctx().copy_text(error.clone());
                }
            });
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum HackrfFailure {
    AccessDenied,
    Disconnected,
    NotDetected,
    Other,
}

fn classify_hackrf_failure(error: &str) -> Option<HackrfFailure> {
    let error = error.to_ascii_lowercase();
    if !error.contains("hackrf") {
        return None;
    }
    if is_usb_access_error(&error) {
        Some(HackrfFailure::AccessDenied)
    } else if is_usb_disconnected_error(&error) {
        Some(HackrfFailure::Disconnected)
    } else if error.contains("no hackrf device found") {
        Some(HackrfFailure::NotDetected)
    } else {
        Some(HackrfFailure::Other)
    }
}

fn is_usb_access_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "access denied",
        "permission denied",
        "operation not permitted",
        "insufficient permission",
        "winusb",
        "os error 5",
        "error 5",
    ]
    .iter()
    .any(|marker| error.contains(marker))
}

fn is_usb_disconnected_error(error: &str) -> bool {
    let error = error.to_ascii_lowercase();
    [
        "disconnected",
        "no such device",
        "device not found",
        "device has been removed",
        "not connected",
        "broken pipe",
        "os error 19",
        "error 19",
    ]
    .iter()
    .any(|marker| error.contains(marker))
}

pub(super) fn show_usb_access_guidance(ui: &mut egui::Ui) {
    #[cfg(target_os = "windows")]
    ui.label(tr(
        ui,
        "Windows: install the WinUSB driver for HackRF with Zadig.",
        "Windows: установите драйвер WinUSB для HackRF с помощью Zadig.",
    ));
    #[cfg(target_os = "linux")]
    ui.label(tr(
        ui,
        "Linux: install a HackRF udev rule and reconnect the device.",
        "Linux: установите правило udev для HackRF и переподключите устройство.",
    ));
}

pub(crate) fn show_output_summary(ui: &mut egui::Ui, app: &MyApp) {
    let bytes_sent = active_output_bytes(app);
    let (summary, details) = output_description(ui, app);
    let summary = tr_format!(
        ui,
        "{summary} · {:.2} MS/s · {:.2} MB output",
        "{summary} · {:.2} млн отсч./с · {:.2} МБ на выходе",
        app.effective_sample_rate() as f64 / 1_000_000.0,
        bytes_sent as f64 / 1_000_000.0,
    );
    crate::ui::widgets::status_message(ui, summary, egui::Color32::WHITE).on_hover_text(details);
}

fn active_output_bytes(app: &MyApp) -> u64 {
    let active_state = if app.sim_thread.is_some() {
        Some(&app.sim_state)
    } else if app.sim_static_thread.is_some() {
        Some(&app.sim_static_state)
    } else if app.sim_interactive_thread.is_some() {
        Some(&app.sim_interactive_state)
    } else {
        None
    };
    active_state
        .and_then(|state| state.lock().ok().map(|state| state.bytes_sent))
        .unwrap_or_default()
}

#[expect(
    clippy::too_many_lines,
    reason = "localizes the concise status text and tooltip for each supported output sink"
)]
fn output_description(ui: &egui::Ui, app: &MyApp) -> (String, String) {
    match &app.sim_output_type {
        SimOutputType::HackRf => {
            let state = if is_rf_output_active(app) {
                tr(ui, "RF output active", "Идёт передача радиосигнала")
            } else if let Some(devices) = &app.hackrf_check.devices {
                if devices
                    .iter()
                    .any(|device| device.firmware_version.is_some())
                {
                    tr(
                        ui,
                        "HackRF connected — idle",
                        "HackRF подключён, передачи нет",
                    )
                } else if devices.is_empty() {
                    tr(ui, "HackRF not detected", "HackRF не обнаружен")
                } else {
                    tr(
                        ui,
                        "HackRF detected but inaccessible",
                        "HackRF обнаружен, но недоступен",
                    )
                }
            } else if app.hackrf_check.error.is_some() {
                tr(ui, "HackRF check failed", "Ошибка проверки HackRF")
            } else {
                tr(
                    ui,
                    "HackRF selected — status unknown",
                    "Выбран HackRF — состояние неизвестно",
                )
            };
            let amp = if app.sim_amp_enable {
                tr(ui, "on", "включён")
            } else {
                tr(ui, "off", "выключен")
            };
            (
                tr_format!(
                    ui,
                    "{state} · {:.2} MHz · TX {} dB · amp {amp}",
                    "{state} · {:.2} МГц · усиление TX: {} дБ · ВЧ-усилитель {amp}",
                    app.sim_center_freq as f64 / 1_000_000.0,
                    app.sim_txvga_gain,
                ),
                tr(
                    ui,
                    "RF transmission via HackRF One.",
                    "Передача радиосигнала через HackRF One.",
                )
                .to_owned(),
            )
        }
        SimOutputType::IqFile => {
            let file_name = std::path::Path::new(&app.sim_iq_file_path)
                .file_name()
                .map_or_else(
                    || tr(ui, "(not set)", "(не задано)").to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
            (
                tr_format!(
                    ui,
                    "File output · IQ · {file_name}",
                    "Вывод в файл · IQ · {file_name}",
                ),
                tr_format!(
                    ui,
                    "IQ output path: {}",
                    "Путь выходного файла IQ: {}",
                    app.sim_iq_file_path,
                ),
            )
        }
        SimOutputType::PortaPackC8 => {
            let file_name = std::path::Path::new(&app.sim_portapack_c8_path)
                .file_name()
                .map_or_else(
                    || tr(ui, "(not set)", "(не задано)").to_owned(),
                    |name| name.to_string_lossy().into_owned(),
                );
            (
                tr_format!(
                    ui,
                    "File output · PortaPack C8 · {file_name}",
                    "Вывод в файл · PortaPack C8 · {file_name}",
                ),
                tr_format!(
                    ui,
                    "Creates {} and matching .TXT metadata (GPS L1 1575.42 MHz).",
                    "Создаёт {} и соответствующий файл метаданных .TXT (GPS L1, 1575,42 МГц).",
                    app.sim_portapack_c8_path,
                ),
            )
        }
        SimOutputType::Udp => {
            let summary = tr_format!(ui, "Output: UDP · {}", "Выход: UDP · {}", app.sim_udp_addr,);
            (
                summary.clone(),
                tr_format!(
                    ui,
                    "Streaming IQ samples to {}.",
                    "Передача отсчётов IQ на адрес {}.",
                    app.sim_udp_addr,
                ),
            )
        }
        SimOutputType::Tcp => (
            tr_format!(
                ui,
                "Output: TCP server · port {}",
                "Выход: сервер TCP · порт {}",
                app.sim_tcp_port,
            ),
            tr(
                ui,
                "Waits for one TCP client, then streams IQ samples.",
                "Ожидает подключения одного клиента TCP, затем передаёт отсчёты IQ.",
            )
            .to_owned(),
        ),
        SimOutputType::Null => (
            tr(
                ui,
                "Output: Null · samples discarded",
                "Выход: без вывода · отсчёты отбрасываются",
            )
            .to_owned(),
            tr(
                ui,
                "Generates the signal without writing or transmitting IQ samples.",
                "Формирует сигнал без записи или передачи отсчётов IQ.",
            )
            .to_owned(),
        ),
    }
}

fn is_rf_output_active(app: &MyApp) -> bool {
    [
        &app.sim_state,
        &app.sim_static_state,
        &app.sim_interactive_state,
    ]
    .into_iter()
    .any(|state| {
        state
            .lock()
            .is_ok_and(|state| state.status == SimStatus::Running)
    })
}

fn show_position(ui: &mut egui::Ui, state: &SimState) {
    ui.label(tr_format!(
        ui,
        "Position: {:.6}°, {:.6}°  alt {:.1} m",
        "Координаты: {:.6}°, {:.6}°  высота {:.1} м",
        state.lat_deg,
        state.lon_deg,
        state.height_m,
    ))
    .on_hover_text(tr(
        ui,
        "Most recent simulated receiver position (lat, lon, height).",
        "Последнее положение виртуального приёмника (широта, долгота, высота).",
    ));
}

pub(crate) fn show_sdr_gps_page(app: &mut MyApp, ui: &mut egui::Ui, ctx: &egui::Context) {
    ui.add_space(4.0);

    match app.sim_tab {
        SimTab::Dynamic => show_sim_dynamic_tab(app, ui),
        SimTab::Static => show_sim_static_tab(app, ui),
        SimTab::Interactive => show_sim_interactive_tab(app, ui, ctx),
        SimTab::Settings => show_sim_settings_tab(app, ui),
    }
}

#[cfg(test)]
mod tests {
    use std::path::Path;

    use super::{SimOutputType, TransportIcon, egui, show_output_summary};

    #[test]
    fn transport_controls_load_icons_without_emoji_fonts() {
        let context = crate::ui::fonts::test_context();
        egui_extras::install_image_loaders(&context);

        for (icon, label) in [
            (TransportIcon::Play, "Start"),
            (TransportIcon::Pause, "Pause"),
            (TransportIcon::Stop, "Stop"),
        ] {
            let mut output = context.run_ui(egui::RawInput::default(), |ui| {
                ui.add(icon.button(ui, label));
            });
            let loaded = output
                .textures_delta
                .set
                .iter()
                .any(|(id, _)| *id != egui::TextureId::default());
            output.textures_delta.clear();
            assert!(loaded, "{label} icon did not load");
        }
    }
    use crate::{MyApp, app::Language, ui::language::set_language};

    #[test]
    fn output_summary_shows_the_selected_sink_and_its_destination() {
        let context = crate::ui::fonts::test_context();
        let mut app = MyApp {
            sim_center_freq: 1_575_420_000,
            sim_iq_file_path: Path::new("captures").join("test.iq").display().to_string(),
            sim_portapack_c8_path: Path::new("captures").join("test.C8").display().to_string(),
            sim_udp_addr: "192.0.2.1:4567".to_owned(),
            sim_tcp_port: 4321,
            ..MyApp::default()
        };

        for (output_type, expected) in [
            (SimOutputType::HackRf, "HackRF selected — status unknown"),
            (SimOutputType::IqFile, "File output · IQ · test.iq"),
            (
                SimOutputType::PortaPackC8,
                "File output · PortaPack C8 · test.C8",
            ),
            (SimOutputType::Udp, "Output: UDP · 192.0.2.1:4567"),
            (SimOutputType::Tcp, "Output: TCP server · port 4321"),
            (SimOutputType::Null, "Output: Null · samples discarded"),
        ] {
            app.sim_output_type = output_type;
            set_language(&context, Language::English);
            let output =
                crate::ui::fonts::run_test_ui(&context, egui::RawInput::default(), |root_ui| {
                    egui::CentralPanel::default().show(root_ui, |ui| {
                        show_output_summary(ui, &app);
                    });
                });
            assert!(
                output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text) if text.galley.text().starts_with(expected))
                }),
                "missing output summary: {expected}"
            );
        }
    }

    #[test]
    fn hackrf_failures_are_distinguished_for_actionable_messages() {
        assert_eq!(
            super::classify_hackrf_failure("HackRF error: USB error: access denied"),
            Some(super::HackrfFailure::AccessDenied)
        );
        assert_eq!(
            super::classify_hackrf_failure("HackRF transfer error: device disconnected"),
            Some(super::HackrfFailure::Disconnected)
        );
        assert_eq!(
            super::classify_hackrf_failure("No HackRF device found"),
            Some(super::HackrfFailure::NotDetected)
        );
    }

    #[test]
    fn first_run_output_defaults_to_hackrf() {
        assert!(SimOutputType::default() == SimOutputType::HackRf);
        assert!(MyApp::default().sim_output_type == SimOutputType::HackRf);
    }

    #[test]
    fn hackrf_output_summary_distinguishes_idle_and_active() {
        let context = crate::ui::fonts::test_context();
        let mut app = MyApp {
            sim_output_type: SimOutputType::HackRf,
            ..MyApp::default()
        };
        app.hackrf_check.devices = Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
            firmware_version: Some("2024.02.1".to_owned()),
            error: None,
        }]);
        for (status, english, russian) in [
            (
                crate::simulator::SimStatus::Idle,
                "HackRF connected — idle",
                "HackRF подключён, передачи нет",
            ),
            (
                crate::simulator::SimStatus::Running,
                "RF output active",
                "Идёт передача радиосигнала",
            ),
        ] {
            app.sim_state.lock().expect("lock simulation state").status = status;
            for (language, expected) in [(Language::English, english), (Language::Russian, russian)]
            {
                set_language(&context, language);
                let output =
                    crate::ui::fonts::run_test_ui(&context, egui::RawInput::default(), |root_ui| {
                        egui::CentralPanel::default().show(root_ui, |ui| {
                            show_output_summary(ui, &app);
                        });
                    });
                assert!(output.shapes.iter().any(|shape| {
                    matches!(&shape.shape, egui::Shape::Text(text)
                        if text.galley.text().starts_with(expected))
                }));
            }
        }
    }
}
