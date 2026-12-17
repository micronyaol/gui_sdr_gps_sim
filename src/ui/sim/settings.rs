//! Settings tab - simulation and `HackRF` options shared by all three simulators.

use eframe::egui;

use crate::app::{HackrfModeAction, HackrfOperatingMode, MyApp};
use crate::ui::language::{tr, tr_format};
use crate::ui::widgets::{app_window, group_full_width, section_title};

#[expect(
    clippy::too_many_lines,
    reason = "settings tab: simulation-settings group and HackRF-settings group shared by both simulators"
)]
pub(crate) fn show_sim_settings_tab(app: &mut MyApp, ui: &mut egui::Ui) {
    // Settings are locked while either simulator is running.
    let either_running = app.sim_thread.is_some()
        || app.sim_static_thread.is_some()
        || app.sim_interactive_thread.is_some()
        || app.sim_rinex_analysis.is_some();

    ui.add_space(4.0);
    ui.add_space(6.0);

    group_full_width(ui, |ui| {
        section_title(ui, ("Application Settings", "Настройки приложения"));
        let mut portable = app.portable_mode;
        if ui
            .checkbox(
                &mut portable,
                tr(ui, "Portable mode", "Переносной режим"),
            )
            .on_hover_text(tr(
                ui,
                "Store settings next to the executable instead of the user data directory. Takes effect on next launch.",
                "Хранить настройки рядом с программой вместо пользовательского каталога. Действует при следующем запуске.",
            ))
            .changed()
        {
            match crate::portable::switch(app, portable) {
                Ok(()) => {
                    app.portable_mode = portable;
                    app.portable_error = None;
                }
                Err(error) => {
                    log::error!("{error}");
                    app.portable_error = Some(crate::app::UiError::diagnostic(
                        error,
                        "Не удалось изменить переносной режим",
                    ));
                }
            }
        }
        show_offline_map_controls(app, ui);
        crate::updater::show_update_controls(app, ui);
    });
    ui.add_space(8.0);

    // ── RINEX navigation data ─────────────────────────────────────────────────
    ui.add_enabled_ui(!either_running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("RINEX Navigation Data", "Навигационные данные RINEX"));
            show_rinex_file_controls(app, ui);
        });
    });
    show_rinex_sources(app, ui);
    ui.add_space(8.0);

    ui.add_enabled_ui(!either_running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("RINEX Updates", "Обновление данных RINEX"));
            show_rinex_download_controls(app, ui);
        });
    });
    ui.add_space(8.0);

    // ── Output Sink ───────────────────────────────────────────────────────────
    ui.add_enabled_ui(!either_running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("Output Sink", "Вывод сигнала"));

            ui.horizontal(|ui| {
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::HackRf,
                    "HackRF",
                )
                .on_hover_text(tr(
                    ui,
                    "Transmit via HackRF One USB device.",
                    "Передавать сигнал через HackRF One по USB.",
                ));
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::IqFile,
                    tr(ui, "IQ File", "Файл IQ"),
                )
                .on_hover_text(tr(
                    ui,
                    "Write raw 8-bit IQ samples to a file.",
                    "Записывать необработанные 8-битные отсчёты IQ в файл.",
                ));
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::PortaPackC8,
                    "PortaPack C8",
                )
                .on_hover_text(tr(
                    ui,
                    "Write a PortaPack GPS Sim C8 file with its required TXT metadata.",
                    "Создать файл C8 для GPS Sim на PortaPack и обязательный файл метаданных TXT.",
                ));
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::Udp,
                    "UDP",
                )
                .on_hover_text(tr(
                    ui,
                    "Stream IQ samples over UDP.",
                    "Отправлять отсчёты IQ по UDP.",
                ));
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::Tcp,
                    tr(ui, "TCP Server", "Сервер TCP"),
                )
                .on_hover_text(tr(
                    ui,
                    "Stream IQ samples over TCP (waits for one client connection).",
                    "Отправлять отсчёты IQ по TCP после подключения одного клиента.",
                ));
                ui.selectable_value(
                    &mut app.sim_output_type,
                    crate::simulator::SimOutputType::Null,
                    tr(ui, "Null", "Без вывода"),
                )
                .on_hover_text(tr(
                    ui,
                    "Discard output — useful for testing.",
                    "Не выводить сигнал. Полезно для тестирования.",
                ));
            });

            match app.sim_output_type {
                crate::simulator::SimOutputType::IqFile => {
                    ui.horizontal(|ui| {
                        ui.label(tr(ui, "File path:", "Путь к файлу:"));
                        ui.text_edit_singleline(&mut app.sim_iq_file_path);
                        if ui
                            .add_enabled(
                                app.sim_iq_dialog.is_none(),
                                egui::Button::new(tr(ui, "Select file…", "Выбрать файл…")),
                            )
                            .clicked()
                        {
                            let path = std::path::Path::new(&app.sim_iq_file_path);
                            let start_dir = path
                                .parent()
                                .filter(|dir| !dir.as_os_str().is_empty())
                                .map(std::path::Path::to_path_buf);
                            let file_name = path
                                .file_name()
                                .map_or_else(String::new, |name| name.to_string_lossy().into());
                            app.sim_iq_dialog = Some(crate::simulator::save_file_dialog(
                                tr(ui, "Select IQ output file", "Куда сохранить файл IQ"),
                                &[(tr(ui, "IQ files", "Файлы IQ"), &["iq"])],
                                start_dir,
                                file_name,
                            ));
                        }
                    });
                }
                crate::simulator::SimOutputType::PortaPackC8 => {
                    ui.horizontal(|ui| {
                        ui.label(tr(ui, "C8 file path:", "Путь к файлу C8:"));
                        ui.text_edit_singleline(&mut app.sim_portapack_c8_path);
                        if ui
                            .add_enabled(
                                app.sim_portapack_c8_dialog.is_none(),
                                egui::Button::new(tr(ui, "Select file…", "Выбрать файл…")),
                            )
                            .clicked()
                        {
                            let path = std::path::Path::new(&app.sim_portapack_c8_path);
                            let start_dir = path
                                .parent()
                                .filter(|dir| !dir.as_os_str().is_empty())
                                .map(std::path::Path::to_path_buf);
                            let file_name = path
                                .file_name()
                                .map_or_else(String::new, |name| name.to_string_lossy().into());
                            app.sim_portapack_c8_dialog = Some(crate::simulator::save_file_dialog(
                                tr(
                                    ui,
                                    "Select PortaPack C8 output file",
                                    "Куда сохранить файл C8 для PortaPack",
                                ),
                                &[(
                                    tr(ui, "PortaPack C8 files", "Файлы C8 для PortaPack"),
                                    &["c8"],
                                )],
                                start_dir,
                                file_name,
                            ));
                        }
                    });
                    show_sample_rate_controls(app, ui);
                }
                crate::simulator::SimOutputType::Udp => {
                    ui.horizontal(|ui| {
                        ui.label(tr(
                            ui,
                            "Destination (host:port):",
                            "Назначение (хост:порт):",
                        ));
                        ui.text_edit_singleline(&mut app.sim_udp_addr)
                            .on_hover_text(tr(
                                ui,
                                "e.g. 127.0.0.1:4567",
                                "Например, 127.0.0.1:4567",
                            ));
                    });
                }
                crate::simulator::SimOutputType::Tcp => {
                    ui.horizontal(|ui| {
                        ui.label(tr(ui, "Listen port:", "Порт прослушивания:"));
                        ui.add(
                            egui::DragValue::new(&mut app.sim_tcp_port).range(1024_u16..=65535_u16),
                        );
                    });
                }
                _ => {}
            }
        });
    });

    if app.sim_output_type == crate::simulator::SimOutputType::HackRf {
        if !either_running
            && app.hackrf_check.scan_rx.is_none()
            && app.hackrf_check.monitor_rx.is_none()
            && app.hackrf_check.devices.is_none()
            && app.hackrf_check.error.is_none()
        {
            app.rescan_hackrf();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
        ui.add_space(8.0);

        // ── HackRF settings ───────────────────────────────────────────────────
        ui.add_enabled_ui(!either_running, |ui| {
            group_full_width(ui, |ui| {
                section_title(ui, ("HackRF Settings", "Настройки HackRF"));
                show_hackrf_device_check(app, ui, !either_running);

                ui.horizontal(|ui| {
                    ui.label(tr(ui, "TX VGA Gain:", "Усиление TX VGA:")).on_hover_text(tr(ui,
                    "Transmit Variable Gain Amplifier level (0–47 dB). \
                         Higher values increase the transmitted signal power.",
                    "Усиление регулируемого усилителя передатчика (0–47 дБ). \
                     Чем выше значение, тем больше мощность сигнала.",
                ));
                ui.add(egui::Slider::new(&mut app.sim_txvga_gain, 0..=47).suffix(tr(ui, " dB", " дБ")))
                    .on_hover_text(tr(ui,
                        "HackRF TX VGA gain in dB (0–47). \
                         Increase carefully; strong signals can interfere with nearby receivers.",
                        "Усиление TX VGA HackRF в дБ (0–47). Повышайте осторожно: \
                         сильный сигнал может мешать ближайшим приёмникам.",
                    ));
                });
                show_sample_rate_controls(app, ui);
                ui.horizontal(|ui| {
                    ui.label(tr(ui, "Centre frequency:", "Центральная частота:"));
                    ui.add(
                        egui::DragValue::new(&mut app.sim_center_freq)
                            .range(1_u64..=6_000_000_000_u64)
                            .speed(100_000.0)
                            .suffix(tr(ui, " Hz", " Гц")),
                    )
                    .on_hover_text(tr(ui,
                        "RF centre frequency transmitted by the HackRF. \
                         Default: 1 575 420 000 Hz (GPS L1 C/A).",
                        "Центральная частота передачи HackRF. По умолчанию: 1 575 420 000 Гц (GPS L1 C/A).",
                    ));
                    if ui
                        .small_button("L1")
                        .on_hover_text(tr(ui, "Reset to the GPS L1 C/A centre frequency (1 575 420 000 Hz).",
                            "Восстановить центральную частоту GPS L1 C/A (1 575 420 000 Гц)."))
                        .clicked()
                    {
                        app.sim_center_freq = crate::simulator::GPS_L1_HZ;
                    }
                });
                ui.horizontal(|ui| {
                    ui.label(tr(ui, "Baseband filter:", "Фильтр основной полосы:"))
                        .on_hover_text(tr(ui,
                            "HackRF baseband filter bandwidth. Auto uses twice the sample rate, rounded to a supported filter width.",
                            "Полоса baseband-фильтра HackRF. Автовыбор: удвоенная частота дискретизации, округлённая до поддерживаемой ширины фильтра.",
                        ));
                    let mut auto = !app.sim_baseband_filter_enable;
                    if ui
                        .checkbox(&mut auto, tr(ui, "Auto", "Авто"))
                        .on_hover_text(tr(ui,
                            "Choose the filter bandwidth from the sample rate.",
                            "Выбирать полосу фильтра по частоте дискретизации.",
                        ))
                        .changed()
                    {
                        app.sim_baseband_filter_enable = !auto;
                    }
                    if auto {
                        let bw = crate::gps_sim::hackrf::compute_baseband_filter_bw(
                            (app.effective_sample_rate() as f64 * 2.0) as u32,
                        );
                        ui.label(tr_format!(ui, "{:.2} MHz", "{:.2} МГц", bw as f64 / 1e6));
                    } else {
                        ui.add(
                            egui::DragValue::new(&mut app.sim_baseband_filter)
                                .range(1_750_000_u32..=28_000_000_u32)
                                .speed(250_000.0)
                                .suffix(tr(ui, " Hz", " Гц")),
                        );
                    }
                });
                ui.checkbox(&mut app.sim_amp_enable, tr(ui, "Enable RF Amplifier", "Включить ВЧ-усилитель"))
                    .on_hover_text(tr(ui,
                    "Enable the HackRF on-board RF amplifier (+11 dB). \
                     Use only when the antenna is connected and in a shielded enclosure.",
                    "Включить встроенный ВЧ-усилитель HackRF (+11 дБ). \
                     Используйте только с подключённой антенной внутри экранированного корпуса.",
                ));
            });
        });
    }

    // ── Simulation settings ───────────────────────────────────────────────────
    ui.add_enabled_ui(!either_running, |ui| {
        group_full_width(ui, |ui| {
            section_title(ui, ("Simulation Settings", "Настройки симуляции"));

            ui.horizontal(|ui| {
                ui.label(tr(ui, "Start time:", "Время начала:"))
                    .on_hover_text(tr(ui,
                        "Scenario start time (defaults to now). Format: YYYY/MM/DD,hh:mm:ss  \
                         or \"now\" for current UTC, or leave empty for ephemeris start.",
                        "Время начала сценария (по умолчанию сейчас): YYYY/MM/DD,hh:mm:ss, \
                         «now» (текущее UTC) или пустое поле (время начала эфемерид).",
                    ));
                ui.text_edit_singleline(&mut app.sim_start_time).on_hover_text(tr(ui,
                    "Default: now · YYYY/MM/DD,hh:mm:ss  ·  leave empty for ephemeris start",
                    "По умолчанию: now (текущее время UTC) · YYYY/MM/DD,hh:mm:ss · пустое поле: время эфемерид",
                ));
                if ui
                    .small_button(tr(ui, "Now", "Сейчас"))
                    .on_hover_text(tr(ui, "Set start time to the current UTC time.", "Использовать текущее время UTC."))
                    .clicked()
                {
                    app.sim_start_time = "now".to_owned();
                }
                if ui
                    .small_button(tr(ui, "Clear", "Очистить"))
                    .on_hover_text(tr(ui, "Clear the start time field; the ephemeris reference time will be used.",
                        "Очистить поле и использовать опорное время эфемерид."))
                    .clicked()
                {
                    app.sim_start_time = String::new();
                }
            });
            ui.checkbox(&mut app.sim_time_override, tr(ui, "Overwrite TOC/TOE to start time", "Привязать TOC/TOE к началу сценария"))
                .on_hover_text(tr(ui,
                    "Shifts all ephemeris TOC/TOE values to match the scenario \
                     start time. Allows using any RINEX file at an arbitrary time.",
                    "Сдвигает все значения TOC/TOE эфемерид к началу сценария. \
                     Позволяет использовать файл RINEX для произвольного времени.",
                ));

            ui.checkbox(
                &mut app.sim_ionospheric_disable,
                tr(ui, "Disable ionospheric delay correction", "Отключить поправку на ионосферную задержку"),
            )
            .on_hover_text(tr(ui,
                "Disables the Klobuchar ionospheric model. \
                 Useful for spacecraft scenarios above the ionosphere.",
                "Отключает модель ионосферы Клобучара. \
                 Это полезно для сценариев с космическим аппаратом выше ионосферы.",
            ));

            ui.checkbox(&mut app.sim_tropospheric_delay, tr(ui, "Tropospheric delay (Saastamoinen)", "Тропосферная задержка (модель Саастамойнена)"))
                .on_hover_text(tr(ui,
                    "Adds the Saastamoinen tropospheric delay (standard atmosphere, \
                     70 % humidity) to every pseudorange.",
                    "Добавляет к каждой псевдодальности тропосферную задержку по модели \
                     Саастамойнена (стандартная атмосфера, влажность 70 %).",
                ));

            ui.horizontal(|ui| {
                ui.checkbox(&mut app.sim_fixed_gain_enable, tr(ui, "Fixed gain (disable path loss):", "Фиксированное усиление (без затухания):"))
                    .on_hover_text(tr(ui,
                        "Hold all satellite signals at a constant power level \
                         instead of computing gain from satellite distance.",
                        "Поддерживать постоянную мощность сигналов, не учитывая расстояние до спутников.",
                    ));
                ui.add_enabled(
                    app.sim_fixed_gain_enable,
                    egui::DragValue::new(&mut app.sim_fixed_gain)
                        .range(0.01..=10.0)
                        .speed(0.05)
                        .fixed_decimals(2),
                );
            });

            ui.horizontal(|ui| {
                ui.checkbox(&mut app.sim_leap_enable, tr(ui, "Override leap seconds:", "Задать високосные секунды:"))
                    .on_hover_text(tr(ui,
                        "Override the GPS leap second parameters from the RINEX file.",
                        "Заменить параметры високосных секунд GPS из файла RINEX.",
                    ));
                ui.add_enabled(
                    app.sim_leap_enable,
                    egui::DragValue::new(&mut app.sim_leap_week)
                        .range(0_i32..=9999_i32)
                        .prefix(tr(ui, "week ", "неделя ")),
                )
                .on_hover_text(tr(ui, "GPS week number when the leap second is effective.", "Номер недели GPS, в которую вводится високосная секунда."));
                ui.add_enabled(
                    app.sim_leap_enable,
                    egui::DragValue::new(&mut app.sim_leap_day)
                        .range(1_i32..=7_i32)
                        .prefix(tr(ui, "day ", "день ")),
                )
                .on_hover_text(tr(ui, "Day of week (1 = Sunday … 7 = Saturday).", "День недели (1 — воскресенье, 7 — суббота)."));
                ui.add_enabled(
                    app.sim_leap_enable,
                    egui::DragValue::new(&mut app.sim_leap_delta)
                        .range(-128_i32..=127_i32)
                        .suffix(tr(ui, " s", " с")),
                )
                .on_hover_text(tr(ui, "Delta leap seconds: current GPS − UTC offset in whole seconds.",
                    "Текущая разница между временем GPS и UTC в целых секундах."));
            });

            ui.horizontal(|ui| {
                ui.label(tr(ui, "PPB correction:", "Поправка частоты (ppb):"))
                    .on_hover_text(tr(ui, "Oscillator offset in parts-per-billion. Positive = runs fast → shifts signal frequency down.",
                        "Отклонение частоты генератора в миллиардных долях. Положительное значение означает, что частота генератора выше номинальной; частота сигнала при этом снижается."));
                ui.add(
                    egui::DragValue::new(&mut app.sim_ppb)
                        .range(-500_i32..=500_i32)
                        .suffix(" ppb"),
                );
            });

            ui.horizontal(|ui| {
                ui.label(tr(ui, "Elevation mask:", "Минимальный угол места:"))
                    .on_hover_text(tr(ui, "Minimum satellite elevation angle in degrees. Satellites below this angle are ignored.",
                        "Минимальный угол места спутника в градусах. Спутники ниже этого угла не учитываются."));
                ui.add(
                    egui::Slider::new(&mut app.sim_elevation_mask, 0.0_f64..=45.0)
                        .suffix("°")
                        .step_by(1.0),
                );
            });

            ui.horizontal(|ui| {
                ui.label(tr(ui, "Block PRNs:", "Исключить PRN:"))
                    .on_hover_text(tr(ui, "Comma-separated PRN numbers (1–32) to exclude from simulation, e.g. \"5,12,23\".",
                        "Номера PRN (1–32), исключаемые из симуляции, через запятую, например 5,12,23."));
                ui.text_edit_singleline(&mut app.sim_blocked_prns)
                    .on_hover_text(tr(ui, "e.g. 5,12,23  — leave empty to include all satellites.",
                        "Например, 5,12,23. Оставьте поле пустым, чтобы включить все спутники."));
            });

            ui.add_space(4.0);
            section_title(ui, ("Constellations", "Спутниковые системы"));
            ui.label(
                egui::RichText::new(tr(ui,
                    "Both signals share the 1575.42 MHz carrier and are combined in the same IQ output. \
                     Galileo requires a RINEX 3 multi-GNSS file (e.g. BRDM*.rnx).",
                    "Оба сигнала используют несущую 1575,42 МГц и объединяются в одном потоке IQ. \
                     Для Galileo нужен файл RINEX 3 с данными нескольких систем, например BRDM*.rnx.",
                ))
                .weak()
                .small(),
            );
            ui.horizontal(|ui| {
                // GPS L1 C/A is always enabled.
                let mut gps_always = true;
                ui.add_enabled(false, egui::Checkbox::new(&mut gps_always, "GPS L1 C/A"))
                    .on_hover_text(tr(ui, "GPS L1 C/A is always enabled and cannot be disabled.", "GPS L1 C/A всегда включён."));
                ui.checkbox(&mut app.sim_use_galileo, tr(ui, "Galileo E1  (1575.42 MHz)", "Galileo E1 (1575,42 МГц)"))
                    .on_hover_text(tr(ui,
                        "Include Galileo E1 (E1-B data + E1-C pilot, BOC(1,1), I/NAV). Requires Galileo ephemeris in the RINEX file.",
                        "Включить Galileo E1 (данные E1-B, пилот E1-C, BOC(1,1), I/NAV). В файле RINEX должны быть эфемериды Galileo.",
                    ));
            });
            if app.sim_use_galileo && app.effective_sample_rate() < 4_092_000 {
                ui.label(egui::RichText::new(tr(ui,
                    "Sample rate is below Nyquist for an enabled constellation; its signal will alias.",
                    "Частота дискретизации ниже предела Найквиста для одной из включённых систем: её спектр будет искажён.",
                )).small().color(egui::Color32::YELLOW));
            }

            ui.horizontal(|ui| {
                ui.checkbox(&mut app.sim_log_enable, tr(ui, "Position log:", "Журнал координат:"))
                    .on_hover_text(tr(ui, "Write a CSV position log (time_s,lat_deg,lon_deg,height_m) during the simulation.",
                        "Записывать координаты в CSV (time_s,lat_deg,lon_deg,height_m) во время симуляции."));
                ui.add_enabled(
                    app.sim_log_enable,
                    egui::TextEdit::singleline(&mut app.sim_log_path)
                        .hint_text("sim_position_log.csv"),
                )
                .on_hover_text(tr(ui, "Output path for the position log CSV file.", "Путь к файлу CSV с журналом координат."));
            });
        });
    });

    ui.add_space(8.0);

    if either_running {
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(tr(
                ui,
                "Settings are locked during simulation or RINEX analysis.",
                "Настройки недоступны во время симуляции или анализа RINEX.",
            ))
            .small()
            .color(egui::Color32::GOLD),
        );
    }
}

fn show_hackrf_device_check(app: &mut MyApp, ui: &mut egui::Ui, can_scan: bool) {
    ui.horizontal(|ui| {
        let (status, color) = hackrf_check_summary(ui, &app.hackrf_check);
        ui.label(egui::RichText::new(status).strong().color(color));
        if app.hackrf_check.scan_rx.is_some() {
            ui.spinner();
        }
        if ui
            .add_enabled(
                can_scan
                    && app.hackrf_check.scan_rx.is_none()
                    && !app.hackrf_check.mode_action_running
                    && !app.hackrf_check.mode_action_sent,
                egui::Button::new(tr(ui, "Rescan", "Повторить поиск")),
            )
            .clicked()
        {
            app.rescan_hackrf();
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(100));
        }
    });

    if let Some(action) = app.hackrf_check.mode_action {
        if app.hackrf_check.mode_action_running || app.hackrf_check.mode_action_sent {
            show_hackrf_mode_action_progress(ui, action, app.hackrf_check.mode_action_sent);
        }
    } else {
        match HackrfOperatingMode::detect(&app.hackrf_check) {
            HackrfOperatingMode::Mayhem => {
                show_hackrf_mode_action_button(app, ui, can_scan, HackrfModeAction::SwitchToHackRf);
            }
            HackrfOperatingMode::HackRf => {
                ui.horizontal(|ui| {
                    show_hackrf_mode_action_button(
                        app,
                        ui,
                        can_scan,
                        HackrfModeAction::ResetHackRf,
                    );
                    show_hackrf_mode_action_button(
                        app,
                        ui,
                        can_scan,
                        HackrfModeAction::SwitchToPortaPack,
                    );
                });
            }
            HackrfOperatingMode::Checking
            | HackrfOperatingMode::NotDetected
            | HackrfOperatingMode::Unknown => {}
        }
    }

    if !can_scan {
        ui.label(tr(
            ui,
            "Device checks are paused during a simulation.",
            "Проверка устройства недоступна во время симуляции.",
        ));
    }

    if let Some(error) = &app.hackrf_check.error {
        show_device_check_error(ui, error);
    }

    show_hackrf_mode_action_status(app, ui);

    if let Some(devices) = &app.hackrf_check.devices {
        show_hackrf_devices(ui, devices);
    }
}

fn show_hackrf_mode_action_status(app: &MyApp, ui: &mut egui::Ui) {
    if let Some(error) = &app.hackrf_check.portapack_error {
        ui.colored_label(
            egui::Color32::RED,
            tr(
                ui,
                "Could not read PortaPack information.",
                "Не удалось прочитать данные PortaPack.",
            ),
        );
        ui.collapsing(tr(ui, "Details", "Подробности"), |ui| {
            ui.label(error)
        });
    }
    if let Some(error) = &app.hackrf_check.mode_action_error {
        ui.colored_label(
            egui::Color32::RED,
            tr(
                ui,
                "HackRF mode action failed.",
                "Не удалось изменить режим HackRF.",
            ),
        );
        ui.collapsing(tr(ui, "Details", "Подробности"), |ui| {
            ui.label(error)
        });
    }
}

fn show_hackrf_mode_action_button(
    app: &mut MyApp,
    ui: &mut egui::Ui,
    can_scan: bool,
    action: HackrfModeAction,
) {
    if ui
        .add_enabled(
            can_scan
                && app.hackrf_check.scan_rx.is_none()
                && app.hackrf_check.mode_action_rx.is_none()
                && !app.hackrf_check.mode_action_running
                && !app.hackrf_check.mode_action_sent,
            egui::Button::new(match action {
                HackrfModeAction::SwitchToHackRf => {
                    tr(ui, "Switch to HackRF mode", "Переключить в режим HackRF")
                }
                HackrfModeAction::ResetHackRf => tr(ui, "Reset HackRF", "Перезагрузить HackRF"),
                HackrfModeAction::SwitchToPortaPack => {
                    tr(ui, "Switch to PortaPack", "Переключить в режим PortaPack")
                }
            }),
        )
        .on_hover_text(tr(
            ui,
            match action {
                HackrfModeAction::SwitchToHackRf => {
                    "Sends Mayhem's `hackrf` command. This does not start RF transmission."
                }
                HackrfModeAction::ResetHackRf => {
                    "Resets the device and returns it to HackRF mode, switching back from Mayhem if needed. This does not start RF transmission."
                }
                HackrfModeAction::SwitchToPortaPack => {
                    "Sends a USB reset and succeeds only if PortaPack Mayhem mode is detected. This does not start RF transmission."
                }
            },
            match action {
                HackrfModeAction::SwitchToHackRf => {
                    "Отправляет команду Mayhem `hackrf`. Передача по радио не запускается."
                }
                HackrfModeAction::ResetHackRf => {
                    "Перезагружает устройство и возвращает его в режим HackRF, при необходимости переключаясь обратно из Mayhem. Передача по радио не запускается."
                }
                HackrfModeAction::SwitchToPortaPack => {
                    "Отправляет команду сброса USB; действие считается успешным, только если обнаружен режим PortaPack Mayhem. Передача по радио не запускается."
                }
            },
        ))
        .clicked()
    {
        app.start_hackrf_mode_action(action, ui.ctx().clone());
    }
}

fn show_hackrf_mode_action_progress(
    ui: &mut egui::Ui,
    action: HackrfModeAction,
    waiting_for_reconnect: bool,
) {
    if waiting_for_reconnect {
        let message = match action {
            HackrfModeAction::SwitchToHackRf | HackrfModeAction::ResetHackRf => {
                tr(ui, "Waiting for HackRF mode…", "Ожидание режима HackRF…")
            }
            HackrfModeAction::SwitchToPortaPack => tr(
                ui,
                "Waiting for PortaPack Mayhem mode…",
                "Ожидание режима PortaPack Mayhem…",
            ),
        };
        ui.label(message);
    } else {
        ui.spinner();
        let message = match action {
            HackrfModeAction::SwitchToHackRf => tr(
                ui,
                "Switching to HackRF mode…",
                "Переключение в режим HackRF…",
            ),
            HackrfModeAction::ResetHackRf => tr(ui, "Resetting HackRF…", "Перезагрузка HackRF…"),
            HackrfModeAction::SwitchToPortaPack => tr(
                ui,
                "Switching to PortaPack…",
                "Переключение в режим PortaPack…",
            ),
        };
        ui.label(message);
    }
}

fn hackrf_check_summary(
    ui: &egui::Ui,
    check: &crate::app::HackrfCheckState,
) -> (String, egui::Color32) {
    if check.scan_rx.is_some()
        || (check.monitor_rx.is_some() && check.devices.is_none() && check.error.is_none())
    {
        return (
            tr(ui, "Checking HackRF…", "Проверка HackRF…").to_owned(),
            egui::Color32::GRAY,
        );
    }
    if check.portapack_port.is_some() && check.devices.as_ref().is_none_or(Vec::is_empty) {
        let version = check.portapack_version.as_deref().map_or_else(
            || tr(ui, " (version unavailable)", " (версия недоступна)").to_owned(),
            |version| format!(" {version}"),
        );
        return (
            tr_format!(
                ui,
                "PortaPack Mayhem{version} detected",
                "Обнаружен PortaPack Mayhem{version}",
            ),
            ui.visuals().text_color(),
        );
    }
    if check.error.is_some() {
        return (
            tr(ui, "HackRF check failed", "Ошибка проверки HackRF").to_owned(),
            egui::Color32::RED,
        );
    }
    match &check.devices {
        None => (
            tr(ui, "HackRF status unknown", "Состояние HackRF неизвестно").to_owned(),
            egui::Color32::GRAY,
        ),
        Some(devices) if devices.is_empty() => (
            tr(ui, "HackRF not detected", "HackRF не обнаружен").to_owned(),
            egui::Color32::RED,
        ),
        Some(devices)
            if devices
                .iter()
                .all(|device| device.firmware_version.is_some()) =>
        {
            if devices.len() == 1 {
                let version = devices
                    .first()
                    .and_then(|device| device.firmware_version.as_deref())
                    .unwrap_or_default();
                (
                    tr_format!(ui, "HackRF {version} OK", "HackRF {version} — OK",),
                    ui.visuals().text_color(),
                )
            } else {
                (
                    tr_format!(
                        ui,
                        "{} HackRF devices OK",
                        "Устройств HackRF: {} — OK",
                        devices.len()
                    ),
                    ui.visuals().text_color(),
                )
            }
        }
        Some(_) => (
            tr(
                ui,
                "HackRF detected — access issue",
                "HackRF обнаружен — проблема доступа",
            )
            .to_owned(),
            egui::Color32::RED,
        ),
    }
}

fn show_device_check_error(ui: &mut egui::Ui, error: &str) {
    ui.colored_label(
        egui::Color32::RED,
        tr(ui, "HackRF check failed.", "Проверка HackRF не удалась."),
    );
    if super::is_usb_access_error(error) {
        super::show_usb_access_guidance(ui);
    }
    ui.collapsing(tr(ui, "Details", "Подробности"), |ui| {
        ui.label(error)
    });
}

fn show_hackrf_devices(ui: &mut egui::Ui, devices: &[crate::gps_sim::hackrf::HackrfDeviceStatus]) {
    if devices.len() <= 1 {
        return;
    }
    for (index, device) in devices.iter().enumerate() {
        ui.label(tr_format!(ui, "HackRF One {}", "HackRF One {}", index + 1));
        if let Some(version) = &device.firmware_version {
            ui.colored_label(
                ui.visuals().text_color(),
                tr_format!(ui, "HackRF {version} OK", "HackRF {version} — OK",),
            );
        } else if let Some(error) = &device.error {
            show_device_status_error(ui, error);
        }
    }
}

fn show_device_status_error(ui: &mut egui::Ui, error: &str) {
    let message = if super::is_usb_disconnected_error(error) {
        tr(
            ui,
            "Device disconnected during check.",
            "Устройство отключилось во время проверки.",
        )
    } else if super::is_usb_access_error(error) {
        super::show_usb_access_guidance(ui);
        tr(
            ui,
            "Detected but inaccessible.",
            "Обнаружен, но недоступен.",
        )
    } else {
        tr(
            ui,
            "Detected, but firmware could not be read.",
            "Обнаружен, но не удалось прочитать прошивку.",
        )
    };
    ui.colored_label(egui::Color32::RED, message);
    ui.collapsing(tr(ui, "Details", "Подробности"), |ui| {
        ui.label(error)
    });
}

/// RINEX navigation-file controls: source format, file selection, download and status.
fn show_rinex_file_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    let busy = app.rinex_busy();

    ui.add_space(4.0);

    ui.horizontal(|ui| {
        ui.label(tr(ui, "File:", "Файл:"));
        let (name, full) = app.sim_rinex_path.as_deref().map_or_else(
            || {
                (
                    tr(ui, "No file selected", "Файл не выбран").to_owned(),
                    tr(ui, "No RINEX file selected.", "Файл RINEX не выбран.").to_owned(),
                )
            },
            |path| {
                let name = path
                    .file_name()
                    .map_or_else(String::new, |n| n.to_string_lossy().into_owned());
                (name, path.display().to_string())
            },
        );
        ui.label(egui::RichText::new(name).monospace())
            .on_hover_text(full);
        if ui
            .add_enabled(
                !busy,
                egui::Button::new(tr(ui, "Select file…", "Выбрать файл…")),
            )
            .on_hover_text(tr(
                ui,
                "Choose a RINEX navigation file from disk.",
                "Выберите навигационный файл RINEX на диске.",
            ))
            .clicked()
        {
            app.sim_rinex_dialog = Some(crate::simulator::open_file_dialog(
                tr(
                    ui,
                    "Select RINEX Navigation File",
                    "Выберите навигационный файл RINEX",
                ),
                &[(
                    tr(ui, "RINEX Navigation", "Навигационные файлы RINEX"),
                    &[
                        "nav", "n", "rnx", "gz", "22n", "23n", "24n", "25n", "26n", "27n",
                    ],
                )],
                crate::rinex::rinex_dir().ok(),
            ));
        }
    });
}

fn show_offline_map_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    let busy = app.map_download.is_some();
    let downloaded = crate::offline_map::downloaded_at();
    ui.horizontal(|ui| {
        ui.label(tr(ui, "Offline base map:", "Офлайн-карта:"))
            .on_hover_text(tr(
                ui,
                "Downloads a small OpenStreetMap base map (world overview plus about 100 km around the current map view) so maps work without internet.",
                "Скачивает небольшую базовую карту OpenStreetMap (обзор мира и около 100 км вокруг текущего вида карты) для работы без интернета.",
            ));
        let label = match (busy, downloaded) {
            (true, _) => tr(ui, "Downloading…", "Загрузка…"),
            (false, Some(_)) => tr(ui, "Update map", "Обновить карту"),
            (false, None) => tr(ui, "Download map", "Скачать карту"),
        };
        if ui.add_enabled(!busy, egui::Button::new(label)).clicked() {
            app.download_offline_map(downloaded.is_some(), false);
        }
        if let Some(time) = downloaded {
            let time: chrono::DateTime<chrono::Local> = time.into();
            ui.weak(time.format("%Y-%m-%d").to_string());
        }
    });
}

fn show_sample_rate_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    ui.horizontal(|ui| {
        ui.label(tr(ui, "Sample Rate:", "Частота дискретизации:"))
            .on_hover_text(tr(
                ui,
                "Baseband IQ sample rate for all outputs. Auto uses 3 MHz for GPS only and 5 MHz when Galileo is enabled. Below 2.046 MHz, GPS L1 C/A aliases and receiver performance may degrade.",
                "Частота дискретизации IQ для всех выходов. Автовыбор: 3 МГц для GPS и 5 МГц при включённой Galileo. Ниже 2,046 МГц спектр GPS L1 C/A искажается, что может ухудшить работу приёмника.",
            ));
        ui.checkbox(&mut app.sim_sample_rate_auto, tr(ui, "Auto", "Авто"))
            .on_hover_text(tr(
                ui,
                "Choose the sample rate from the enabled constellations.",
                "Выбирать частоту по включённым спутниковым системам.",
            ));
        if app.sim_sample_rate_auto {
            ui.label(tr_format!(
                ui,
                "{:.2} MHz",
                "{:.2} МГц",
                app.effective_sample_rate() as f64 / 1e6
            ));
        } else {
            ui.add(
                egui::Slider::new(&mut app.sim_frequency, 1_250_000..=20_000_000)
                    .suffix(tr(ui, " Hz", " Гц"))
                    .step_by(50_000.0),
            )
            .on_hover_text(tr(
                ui,
                "Baseband sample rate in Hz (1.25 – 20 MHz, in 50 kHz steps).",
                "Частота дискретизации в Гц (1,25–20 МГц, шаг 50 кГц).",
            ));
        }
    });
}

fn show_rinex_download_controls(app: &mut MyApp, ui: &mut egui::Ui) {
    let busy = app.rinex_busy();
    if ui
        .checkbox(
            &mut app.sim_rinex_auto_update,
            tr(ui, "Update automatically", "Обновлять автоматически"),
        )
        .on_hover_text(tr(
            ui,
            "While the app is open, download navigation data using the selected format and sources when the current file is missing or out of date. Updates wait until simulations stop.",
            "Пока приложение открыто, скачивать навигационные данные в выбранном формате из настроенных источников, если текущий файл отсутствует или устарел. Обновление начнётся после остановки симуляции.",
        ))
        .changed()
    {
        ui.ctx().request_repaint();
    }
    ui.horizontal(|ui| {
        ui.add_enabled_ui(!busy, |ui| {
            ui.label(tr(ui, "Source format:", "Формат данных:"));
            ui.selectable_value(
                &mut app.sim_rinex_format,
                crate::rinex::RinexFormat::Gps,
                tr(ui, "RINEX 2 GPS", "RINEX 2 (GPS)"),
            )
            .on_hover_text(tr(
                ui,
                "Daily GPS broadcast navigation file.",
                "Суточный файл навигационных данных GPS.",
            ));
            ui.selectable_value(
                &mut app.sim_rinex_format,
                crate::rinex::RinexFormat::MultiGnss,
                tr(ui, "RINEX 3 multi-GNSS", "RINEX 3 (несколько ГНСС)"),
            )
            .on_hover_text(tr(
                ui,
                "Multi-GNSS navigation data, including GPS and Galileo.",
                "Навигационные данные нескольких систем, включая GPS и Galileo.",
            ));
            let source = match app.sim_rinex_format {
                crate::rinex::RinexFormat::Gps => tr(
                    ui,
                    "Query all configured GPS sources and download from the first to reply.",
                    "Запросить данные одновременно у всех настроенных источников GPS и скачать файл с первого сервера, на котором он доступен.",
                ),
                crate::rinex::RinexFormat::MultiGnss => tr(
                    ui,
                    "Query all configured multi-GNSS sources and download from the first to reply.",
                    "Запросить данные нескольких ГНСС одновременно у всех настроенных источников и скачать файл с первого сервера, на котором он доступен.",
                ),
            };
            if ui
                .button(tr(ui, "Download latest file", "Скачать свежие данные"))
                .on_hover_text(source)
                .clicked()
            {
                app.download_rinex();
            }
            if ui
                .button(tr(ui, "Sources…", "Источники…"))
                .on_hover_text(tr(
                    ui,
                    "View the servers used for RINEX downloads.",
                    "Показать серверы, с которых загружаются данные RINEX.",
                ))
                .clicked()
            {
                app.sim_rinex_sources_open = true;
            }
        });
        if app.sim_rinex_download.is_some() {
            match app.sim_rinex_progress {
                Some(progress) => {
                    ui.add(
                        egui::ProgressBar::new(progress)
                            .desired_width(110.0)
                            .show_percentage(),
                    )
                    .on_hover_text(tr(ui, "Download progress", "Ход загрузки"));
                }
                None => {
                    ui.label(tr(ui, "Downloading…", "Загрузка…"));
                }
            }
        } else if app.sim_rinex_analysis.is_some() {
            ui.label(tr(ui, "Analyzing…", "Анализ…"));
        }
    });
}

fn show_rinex_sources(app: &mut MyApp, ui: &egui::Ui) {
    if !app.sim_rinex_sources_open {
        return;
    }

    let max_width = ui.ctx().input(|input| {
        input
            .viewport()
            .monitor_size
            .map_or_else(|| input.content_rect().width(), |size| size.x)
            * 0.5
    });
    let content_width = (max_width - 32.0).max(0.0);
    app_window(tr(
        ui,
        "Navigation Data Sources",
        "Источники навигационных данных",
    ))
    .open(&mut app.sim_rinex_sources_open)
    .min_width(content_width)
    .max_width(content_width)
    .default_width(content_width)
    .resizable(false)
    .show(ui.ctx(), |ui| {
        ui.add(
            egui::Label::new(tr(
                ui,
                "All servers below are queried at the same time for each date, starting with today (UTC). The first server to reply with the file is used.",
                "Поиск начинается с сегодняшней даты по UTC. Для каждой даты приложение одновременно обращается ко всем серверам в списке и скачивает файл с первого сервера, на котором он доступен.",
            ))
            .wrap(),
        );
        egui::ScrollArea::horizontal()
            .id_salt("rinex_source_table_scroll")
            .max_width(content_width)
            .show(ui, |ui| {
                egui::Grid::new("rinex_source_table")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong(tr(ui, "Server name", "Имя сервера"));
                        ui.strong("URL");
                        ui.end_row();
                        show_source_order(ui, "RINEX 2", &app.sim_rinex_gps_sources);
                        show_source_order(ui, "RINEX 3", &app.sim_rinex_multi_sources);
                    });
            });
    });
}

fn show_source_order(ui: &mut egui::Ui, title: &str, sources: &[crate::rinex::RinexSource]) {
    ui.strong(title);
    ui.label("");
    ui.end_row();
    for source in sources.iter().copied() {
        ui.label(source.name());
        ui.hyperlink_to(source.base_url(), source.base_url());
        ui.end_row();
    }
}

/// Renders a file-selection row with a label, the selected filename, and a
/// Browse button. Returns `true` when Browse is clicked.
pub(crate) fn sim_file_row(
    ui: &mut egui::Ui,
    label: &str,
    current: &Option<std::path::PathBuf>,
    dialog_open: bool,
) -> bool {
    let mut browse_clicked = false;
    ui.horizontal(|ui| {
        ui.label(format!("{label}:"));
        let display = current
            .as_deref()
            .and_then(|p| p.file_name())
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_else(|| tr(ui, "None selected", "Файл не выбран").to_owned());
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            let btn_text = if dialog_open {
                "…"
            } else {
                tr(ui, "Browse…", "Обзор…")
            };
            if ui
                .add_enabled(!dialog_open, egui::Button::new(btn_text))
                .on_hover_text(tr_format!(
                    ui,
                    "Select the {label} file.",
                    "Выберите файл: {label}."
                ))
                .clicked()
            {
                browse_clicked = true;
            }
            ui.label(egui::RichText::new(display).monospace().weak())
                .on_hover_text(tr(
                    ui,
                    "Currently selected file.",
                    "Текущий выбранный файл.",
                ));
        });
    });
    browse_clicked
}

#[cfg(test)]
mod tests {
    use super::{show_sample_rate_controls, show_sim_settings_tab};
    use crate::ui::fonts::run_test_ui;
    use crate::{MyApp, simulator::SimOutputType};
    use eframe::egui;

    fn renders_hackrf_settings(output_type: SimOutputType) -> (bool, bool) {
        let context = crate::ui::fonts::test_context();
        let mut app = MyApp {
            sim_output_type: output_type,
            hackrf_check: crate::app::HackrfCheckState {
                devices: Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
                    firmware_version: Some("v2.4.0".to_owned()),
                    error: None,
                }]),
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(
            &context,
            egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1600.0, 2400.0),
                )),
                ..egui::RawInput::default()
            },
            |root_ui| {
                egui::CentralPanel::default().show(root_ui, |ui| {
                    show_sim_settings_tab(&mut app, ui);
                });
            },
        );

        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");
        (
            rendered_text.contains("HackRF Settings"),
            rendered_text.contains("HackRF v2.4.0 OK"),
        )
    }

    #[test]
    fn hackrf_settings_are_only_shown_for_hackrf_output() {
        assert_eq!(renders_hackrf_settings(SimOutputType::HackRf), (true, true));
        for output_type in [
            SimOutputType::IqFile,
            SimOutputType::Udp,
            SimOutputType::Tcp,
            SimOutputType::Null,
        ] {
            assert_eq!(renders_hackrf_settings(output_type), (false, false));
        }
        assert_eq!(
            renders_hackrf_settings(SimOutputType::PortaPackC8),
            (false, false)
        );
    }

    #[test]
    fn firmware_status_uses_the_compact_hackrf_ok_label() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let check = crate::app::HackrfCheckState {
            devices: Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
                firmware_version: Some("v2.4.0".to_owned()),
                error: None,
            }]),
            ..crate::app::HackrfCheckState::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                let (summary, _) = super::hackrf_check_summary(ui, &check);
                ui.label(summary);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("HackRF v2.4.0 OK"));
        assert!(!rendered_text.contains("Device Check"));
    }

    #[test]
    fn missing_hackrf_status_is_shown_once_without_device_identifiers() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                devices: Some(Vec::new()),
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert_eq!(rendered_text.matches("HackRF not detected").count(), 1);
        assert!(!rendered_text.contains("Switch to HackRF mode"));
        assert!(!rendered_text.contains("Reset HackRF"));
        assert!(!rendered_text.contains("test-serial"));
    }

    #[test]
    fn detected_portapack_replaces_missing_hackrf_and_offers_mode_switch() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                devices: Some(Vec::new()),
                portapack_port: Some("COM9".to_owned()),
                portapack_version: Some("v2026.12.16".to_owned()),
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("PortaPack Mayhem v2026.12.16 detected"));
        assert!(rendered_text.contains("Switch to HackRF mode"));
        assert!(!rendered_text.contains("Monitoring"));
        assert!(!rendered_text.contains("HackRF mode leaves the Mayhem UI"));
        assert!(!rendered_text.contains("HackRF not detected"));
        assert!(!rendered_text.contains("COM9"));
    }

    #[test]
    fn detected_hackrf_offers_reset_and_portapack_switch_actions() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                devices: Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
                    firmware_version: Some("v2.4.0".to_owned()),
                    error: None,
                }]),
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("HackRF v2.4.0 OK"));
        assert!(rendered_text.contains("Reset HackRF"));
        assert!(rendered_text.contains("Switch to PortaPack"));
        assert!(!rendered_text.contains("Switch to HackRF mode"));
    }

    #[test]
    fn portapack_switch_waiting_state_remains_visible_during_usb_reenumeration() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                mode_action: Some(crate::app::HackrfModeAction::SwitchToPortaPack),
                mode_action_sent: true,
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("Waiting for PortaPack Mayhem mode"));
    }

    #[test]
    fn hackrf_reset_waits_for_hackrf_mode() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                mode_action: Some(crate::app::HackrfModeAction::ResetHackRf),
                mode_action_sent: true,
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("Waiting for HackRF mode"));
    }

    #[test]
    fn portapack_switch_waits_for_mayhem_mode_confirmation() {
        let context = crate::ui::fonts::test_context();
        crate::ui::language::set_language(&context, crate::app::Language::English);
        let mut app = MyApp {
            hackrf_check: crate::app::HackrfCheckState {
                mode_action: Some(crate::app::HackrfModeAction::SwitchToPortaPack),
                mode_action_sent: true,
                ..crate::app::HackrfCheckState::default()
            },
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                super::show_hackrf_device_check(&mut app, ui, true);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("Waiting for PortaPack Mayhem mode"));
    }

    #[test]
    fn portapack_sample_rate_controls_share_hackrf_auto_rate() {
        let context = crate::ui::fonts::test_context();
        let mut app = MyApp {
            sim_output_type: SimOutputType::PortaPackC8,
            ..MyApp::default()
        };
        let output = run_test_ui(&context, egui::RawInput::default(), |root_ui| {
            egui::CentralPanel::default().show(root_ui, |ui| {
                show_sample_rate_controls(&mut app, ui);
            });
        });
        let rendered_text = output
            .shapes
            .iter()
            .filter_map(|shape| match &shape.shape {
                egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
                _ => None,
            })
            .collect::<Vec<_>>()
            .join(" ");

        assert!(rendered_text.contains("Auto"));
        assert!(rendered_text.contains("3.00 MHz"));

        app.sim_use_galileo = true;
        assert_eq!(app.effective_sample_rate(), 5_000_000);
    }
}
