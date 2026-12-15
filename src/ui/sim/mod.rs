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

            let rinex_ready = app.sim_rinex_path.is_some()
                && app.sim_rinex_download.is_none()
                && app.sim_rinex_analysis.is_none();
            let coords_ready = |lat: &str, lon: &str, alt: &str| {
                crate::app::parse_sim_location(lat, lon, alt).is_some()
            };
            let ready = rinex_ready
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
                };
            if ui
                .add_enabled(ready, TransportIcon::Play.button(ui, start))
                .on_hover_text(help)
                .clicked()
            {
                match mode {
                    SimTab::Dynamic => app.start_simulation(),
                    SimTab::Static => app.start_static_simulation(),
                    SimTab::Interactive => app.start_interactive_simulation(),
                    SimTab::Settings => {}
                }
            }
        });
    });
    ui.add_space(2.0);
    show_sim_tabs(app, ui);
    ui.separator();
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

fn show_status(ui: &mut egui::Ui, state: &SimState, mode: SimTab, paused: bool) {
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
        ui.horizontal(|ui| {
            ui.colored_label(
                Color32::RED,
                crate::ui::language::diagnostic_text(ui, error, "Технические подробности").as_ref(),
            );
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
    }
}

pub(crate) fn show_output_summary(ui: &mut egui::Ui, app: &MyApp) {
    let bytes_sent = active_output_bytes(app);
    let (summary, details) = output_description(ui, app);
    let summary = tr_format!(
        ui,
        "{summary} · {:.2} MS/s · {:.2} MB output",
        "{summary} · {:.2} Мвыб/с · {:.2} МБ на выходе",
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
            let amp = if app.sim_amp_enable {
                tr(ui, "on", "включён")
            } else {
                tr(ui, "off", "выключен")
            };
            (
                tr_format!(
                    ui,
                    "Output: HackRF · {:.2} MHz · TX {} dB · amp {amp}",
                    "Выход: HackRF · {:.2} МГц · TX {} дБ · усилитель {amp}",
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
                    "Output: IQ file · {file_name}",
                    "Выход: файл IQ · {file_name}",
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
                    "Output: PortaPack C8 · {file_name}",
                    "Выход: PortaPack C8 · {file_name}",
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
            (SimOutputType::HackRf, "Output: HackRF"),
            (SimOutputType::IqFile, "Output: IQ file · test.iq"),
            (SimOutputType::PortaPackC8, "Output: PortaPack C8 · test.C8"),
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
}
