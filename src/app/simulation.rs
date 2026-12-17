//! Starting and stopping the three simulators, plus RINEX download helpers.
//!
//! Each `start_*` method spawns a dedicated OS thread running the matching
//! `simulator::worker` entry point and stores the handles on [`MyApp`].

use std::{
    path::PathBuf,
    sync::mpsc,
    time::{Duration, Instant},
};

use crate::app::MyApp;

const RINEX_CHECK_INTERVAL: Duration = Duration::from_secs(5 * 60);
/// Wait after a failed download before trying again.
const RINEX_RETRY_INTERVAL: Duration = Duration::from_secs(15 * 60);
/// Wait after a successful download whose data is still stale: the server
/// has nothing newer until its next publication, so do not re-request it.
pub(crate) const RINEX_REFRESH_INTERVAL: Duration = Duration::from_secs(60 * 60);

pub(crate) fn parse_sim_location(lat: &str, lon: &str, alt: &str) -> Option<(f64, f64, f64)> {
    let (lat, lon) = crate::geo::parse_lat_lon(lat, lon)?;
    let alt: f64 = alt.trim().parse().ok()?;
    alt.is_finite().then_some((lat, lon, alt))
}

impl MyApp {
    pub(crate) fn rinex_busy(&self) -> bool {
        self.sim_rinex_dialog.is_some()
            || self.sim_rinex_download.is_some()
            || self.sim_rinex_analysis.is_some()
    }

    /// Run due maintenance, returning the time until the next idle check.
    pub(crate) fn poll_rinex_auto_update(&mut self, now: Instant) -> Option<Duration> {
        if !self.sim_rinex_auto_update
            || self.rinex_busy()
            || self.sim_thread.is_some()
            || self.sim_static_thread.is_some()
            || self.sim_interactive_thread.is_some()
        {
            return None;
        }

        let next_check = if let Some(path) = self.sim_rinex_path.clone() {
            let remaining = self.sim_rinex_last_check.map_or(Duration::ZERO, |last| {
                RINEX_CHECK_INTERVAL.saturating_sub(now.saturating_duration_since(last))
            });
            if remaining.is_zero() {
                self.start_rinex_analysis(path, false, now);
                return Some(Duration::ZERO);
            }
            if self.sim_rinex_stale != Some(true) {
                // Fresh data never triggers a download.
                return Some(remaining);
            }
            Some(remaining)
        } else {
            None
        };

        // A stale result right after a successful download is not a reason to
        // download again straight away; only a failed attempt uses the short retry.
        let retry_interval = if self.sim_rinex_dl_error.is_some() {
            RINEX_RETRY_INTERVAL
        } else {
            RINEX_REFRESH_INTERVAL
        };
        if let Some(last_download) = self.sim_rinex_last_download {
            let remaining =
                retry_interval.saturating_sub(now.saturating_duration_since(last_download));
            if !remaining.is_zero() {
                return Some(next_check.map_or(remaining, |check| check.min(remaining)));
            }
        }
        self.start_rinex_download(!self.sim_rinex_constellations_initialized, now);
        Some(Duration::ZERO)
    }

    /// True after a successful download whose data is still stale, until the refresh wait ends.
    pub(crate) fn rinex_refresh_pending(&self, now: Instant) -> bool {
        self.sim_rinex_stale == Some(true)
            && self.sim_rinex_dl_error.is_none()
            && self
                .sim_rinex_last_download
                .is_some_and(|last| now.saturating_duration_since(last) < RINEX_REFRESH_INTERVAL)
    }

    /// Clear a selected navigation file that has been removed from disk.
    pub(crate) fn clear_missing_rinex(&mut self) {
        if let Some(path) = &self.sim_rinex_path
            && matches!(path.try_exists(), Ok(false))
        {
            log::warn!("Selected RINEX file no longer exists: {}", path.display());
            self.sim_rinex_path = None;
            self.sim_rinex_constellations_initialized = false;
            self.sim_rinex_stale = Some(true);
        }
    }

    /// Analyze a newly selected or downloaded navigation file off the UI thread.
    pub(crate) fn analyze_rinex(&mut self, path: PathBuf, initialize_constellations: bool) {
        self.sim_rinex_dl_error = None;
        self.sim_rinex_stale = None;
        self.start_rinex_analysis(path, initialize_constellations, Instant::now());
    }

    fn start_rinex_analysis(
        &mut self,
        path: PathBuf,
        initialize_constellations: bool,
        now: Instant,
    ) {
        let (tx, rx) = mpsc::channel();
        self.sim_rinex_analysis = Some(rx);
        self.sim_rinex_last_check = Some(now);
        std::thread::spawn(move || {
            let result = crate::gps_sim::rinex::load(&path.to_string_lossy())
                .map(|nav| {
                    let galileo = nav.galileo.iter().flatten().any(|e| e.valid);
                    let stale =
                        crate::gps_sim::nav_is_stale(&nav, crate::gps_sim::current_gps_time());
                    crate::app::RinexSelection {
                        path,
                        galileo,
                        stale,
                        initialize_constellations,
                    }
                })
                .map_err(|error| error.to_string());
            if tx.send(result).is_err() {
                log::warn!("RINEX analysis result receiver was dropped");
            }
        });
    }

    pub(crate) fn apply_rinex_selection(&mut self, selection: crate::app::RinexSelection) {
        self.sim_rinex_path = Some(selection.path);
        if selection.initialize_constellations {
            self.sim_use_galileo = selection.galileo;
        }
        self.sim_rinex_constellations_initialized = true;
        self.sim_rinex_stale = Some(selection.stale);
    }

    /// Update the selected file from the source matching its RINEX version.
    pub(crate) fn update_rinex(&mut self) {
        self.sim_rinex_format =
            self.sim_rinex_path
                .as_deref()
                .map_or(self.sim_rinex_format, |path| {
                    let name = path.file_name().map_or_else(String::new, |name| {
                        name.to_string_lossy().to_ascii_uppercase()
                    });
                    if name.ends_with(".RNX") || name.ends_with(".RNX.GZ") {
                        crate::rinex::RinexFormat::MultiGnss
                    } else {
                        crate::rinex::RinexFormat::Gps
                    }
                });
        self.download_rinex();
    }

    /// Starts a RINEX download for the selected format.
    ///
    /// The result is delivered via `sim_rinex_download`; the UI polls it each
    /// frame and analyzes the file on success.
    pub fn download_rinex(&mut self) {
        self.start_rinex_download(true, Instant::now());
    }

    fn start_rinex_download(&mut self, initialize_constellations: bool, now: Instant) {
        let (tx, rx) = mpsc::channel();
        self.sim_rinex_download = Some(rx);
        self.sim_rinex_last_download = Some(now);
        self.sim_rinex_dl_error = None;
        self.sim_rinex_progress = None;
        let (doy, year) = crate::rinex::today_doy_year();
        match self.sim_rinex_format {
            crate::rinex::RinexFormat::Gps => {
                let sources = self.sim_rinex_gps_sources.clone();
                // Use a plain OS thread rather than Tokio's spawn_blocking.  On
                // Windows, spawn_blocking threads can interact with the SChannel TLS
                // certificate-verification machinery (CRL/OCSP via WinHTTP/COM),
                // which can deadlock against eframe's Win32 message pump.  A plain
                // std::thread is fully isolated from both Tokio and the UI thread's
                // COM apartment.
                std::thread::spawn(move || {
                    let progress_tx = tx.clone();
                    let report_progress = move |downloaded, total| {
                        if progress_tx
                            .send(crate::app::RinexDownloadEvent::Progress { downloaded, total })
                            .is_err()
                        {
                            log::debug!("RINEX download progress receiver was dropped");
                        }
                    };
                    let result = crate::rinex::blocking_download_gps(
                        doy,
                        year,
                        &sources,
                        std::sync::Arc::new(report_progress),
                    );
                    if tx
                        .send(crate::app::RinexDownloadEvent::Finished {
                            result,
                            initialize_constellations,
                        })
                        .is_err()
                    {
                        log::warn!("RINEX download result receiver was dropped");
                    }
                });
            }
            crate::rinex::RinexFormat::MultiGnss => {
                let sources = self.sim_rinex_multi_sources.clone();
                self.runtime().spawn(async move {
                    let progress_tx = tx.clone();
                    let report_progress = move |downloaded, total| {
                        if progress_tx
                            .send(crate::app::RinexDownloadEvent::Progress { downloaded, total })
                            .is_err()
                        {
                            log::debug!("RINEX download progress receiver was dropped");
                        }
                    };
                    let result = crate::rinex::download_multi_gnss(
                        doy,
                        year,
                        &sources,
                        std::sync::Arc::new(report_progress),
                    )
                    .await;
                    if tx
                        .send(crate::app::RinexDownloadEvent::Finished {
                            result,
                            initialize_constellations,
                        })
                        .is_err()
                    {
                        log::warn!("RINEX download result receiver was dropped");
                    }
                });
            }
        }
    }

    /// Spawns the simulation worker thread.
    ///
    /// Resets shared state, configures settings from current UI values, and
    /// spawns a thread that drives the GPS signal generator and `HackRF` device.
    pub fn start_simulation(&mut self) {
        use std::sync::atomic::Ordering;

        #[expect(
            clippy::unwrap_used,
            reason = "mutex poison means a prior panic; reset is best-effort"
        )]
        {
            *self.sim_state.lock().unwrap() = crate::simulator::SimState {
                status: crate::simulator::SimStatus::Running,
                ..crate::simulator::SimState::default()
            };
        }
        self.sim_stop_flag.store(false, Ordering::Relaxed);

        let rinex_path = self
            .sim_rinex_path
            .clone()
            .expect("start_simulation requires sim_rinex_path; caller must check");
        let motion_path = self
            .sim_motion_path
            .clone()
            .expect("start_simulation requires sim_motion_path; caller must check");

        let settings = crate::simulator::SimSettings {
            frequency: self.effective_sample_rate(),
            txvga_gain: self.sim_txvga_gain,
            amp_enable: self.sim_amp_enable,
            start_time: if self.sim_start_time.trim().is_empty() {
                None
            } else {
                Some(self.sim_start_time.trim().to_owned())
            },
            time_override: self.sim_time_override,
            ionospheric_disable: self.sim_ionospheric_disable,
            tropospheric_delay: self.sim_tropospheric_delay,
            fixed_gain: self.sim_fixed_gain_enable.then_some(self.sim_fixed_gain),
            center_frequency: self.sim_center_freq,
            baseband_filter: self
                .sim_baseband_filter_enable
                .then_some(self.sim_baseband_filter),
            leap: self.sim_leap_enable.then_some((
                self.sim_leap_week,
                self.sim_leap_day,
                self.sim_leap_delta,
            )),
            ppb: self.sim_ppb,
            elevation_mask_deg: self.sim_elevation_mask,
            blocked_prns: parse_blocked_prns(&self.sim_blocked_prns),
            log_path: self.sim_log_enable.then(|| {
                if self.sim_log_path.trim().is_empty() {
                    "sim_position_log.csv".to_owned()
                } else {
                    self.sim_log_path.trim().to_owned()
                }
            }),
            output_type: self.sim_output_type.clone(),
            iq_file_path: self.sim_iq_file_path.clone(),
            portapack_c8_path: self.sim_portapack_c8_path.clone(),
            udp_addr: self.sim_udp_addr.clone(),
            tcp_port: self.sim_tcp_port,
            use_galileo: self.sim_use_galileo,
        };
        let state = std::sync::Arc::clone(&self.sim_state);
        let stop = std::sync::Arc::clone(&self.sim_stop_flag);
        let pause = std::sync::Arc::clone(&self.sim_pause_flag);
        // Reset pause flag when starting a new simulation.
        pause.store(false, std::sync::atomic::Ordering::Relaxed);

        self.sim_thread = Some(std::thread::spawn(move || {
            crate::simulator::run(&rinex_path, &motion_path, &settings, &state, &stop, &pause);
        }));
    }

    /// Spawns the static looping simulation worker thread.
    ///
    /// Resets shared state, builds `SimSettings` from current
    /// UI values, and spawns a thread that runs the GPS signal generator at a
    /// fixed position in an indefinite loop until the stop flag is set.
    pub fn start_static_simulation(&mut self) {
        use std::sync::atomic::Ordering;

        let Some((lat, lon, alt)) = parse_sim_location(
            &self.sim_static_lat,
            &self.sim_static_lon,
            &self.sim_static_alt,
        ) else {
            self.status = crate::app::AppStatus::Error(crate::app::UiError::new(
                "Enter valid latitude, longitude and altitude.",
                "Введите допустимые широту, долготу и высоту.",
            ));
            return;
        };
        #[expect(
            clippy::unwrap_used,
            reason = "mutex poison means a prior panic; reset is best-effort"
        )]
        {
            *self.sim_static_state.lock().unwrap() = crate::simulator::SimState {
                status: crate::simulator::SimStatus::Running,
                ..crate::simulator::SimState::default()
            };
        }
        self.sim_static_stop_flag.store(false, Ordering::Relaxed);

        let rinex_path = self
            .sim_rinex_path
            .clone()
            .expect("start_static_simulation requires sim_static_rinex_path; caller must check");

        let loop_duration = self.sim_static_loop_duration;

        let settings = crate::simulator::SimSettings {
            frequency: self.effective_sample_rate(),
            txvga_gain: self.sim_txvga_gain,
            amp_enable: self.sim_amp_enable,
            start_time: if self.sim_start_time.trim().is_empty() {
                None
            } else {
                Some(self.sim_start_time.trim().to_owned())
            },
            time_override: self.sim_time_override,
            ionospheric_disable: self.sim_ionospheric_disable,
            tropospheric_delay: self.sim_tropospheric_delay,
            fixed_gain: self.sim_fixed_gain_enable.then_some(self.sim_fixed_gain),
            center_frequency: self.sim_center_freq,
            baseband_filter: self
                .sim_baseband_filter_enable
                .then_some(self.sim_baseband_filter),
            leap: self.sim_leap_enable.then_some((
                self.sim_leap_week,
                self.sim_leap_day,
                self.sim_leap_delta,
            )),
            ppb: self.sim_ppb,
            elevation_mask_deg: self.sim_elevation_mask,
            blocked_prns: parse_blocked_prns(&self.sim_blocked_prns),
            log_path: self.sim_log_enable.then(|| {
                if self.sim_log_path.trim().is_empty() {
                    "sim_position_log.csv".to_owned()
                } else {
                    self.sim_log_path.trim().to_owned()
                }
            }),
            output_type: self.sim_output_type.clone(),
            iq_file_path: self.sim_iq_file_path.clone(),
            portapack_c8_path: self.sim_portapack_c8_path.clone(),
            udp_addr: self.sim_udp_addr.clone(),
            tcp_port: self.sim_tcp_port,
            use_galileo: self.sim_use_galileo,
        };

        let state = std::sync::Arc::clone(&self.sim_static_state);
        let stop = std::sync::Arc::clone(&self.sim_static_stop_flag);

        self.sim_static_thread = Some(std::thread::spawn(move || {
            crate::simulator::run_static_loop(
                &rinex_path,
                lat,
                lon,
                alt,
                loop_duration,
                &settings,
                &state,
                &stop,
            );
        }));
    }

    /// Spawns the interactive simulation worker thread.
    ///
    /// Resets shared state, builds `SimSettings` from current
    /// UI values, resets the [`crate::gps_sim::InteractiveState`] to zero, and
    /// spawns a thread that runs the GPS signal generator driven by egui key events
    /// until the stop flag is set.
    pub fn start_interactive_simulation(&mut self) {
        use std::sync::atomic::Ordering;

        let Some((lat, lon, alt)) = parse_sim_location(
            &self.sim_interactive_lat,
            &self.sim_interactive_lon,
            &self.sim_interactive_alt,
        ) else {
            self.status = crate::app::AppStatus::Error(crate::app::UiError::new(
                "Enter valid latitude, longitude and altitude.",
                "Введите допустимые широту, долготу и высоту.",
            ));
            return;
        };
        self.sim_interactive_map_target = None;
        #[expect(
            clippy::unwrap_used,
            reason = "mutex poison means a prior panic; reset is best-effort"
        )]
        {
            *self.sim_interactive_state.lock().unwrap() = crate::simulator::SimState {
                status: crate::simulator::SimStatus::Running,
                ..crate::simulator::SimState::default()
            };
            *self.sim_interactive_istate.lock().unwrap() =
                crate::gps_sim::InteractiveState::default();
        }
        self.sim_interactive_stop_flag
            .store(false, Ordering::Relaxed);

        let rinex_path = self.sim_rinex_path.clone().expect(
            "start_interactive_simulation requires sim_interactive_rinex_path; caller must check",
        );

        let settings = crate::simulator::SimSettings {
            frequency: self.effective_sample_rate(),
            txvga_gain: self.sim_txvga_gain,
            amp_enable: self.sim_amp_enable,
            start_time: if self.sim_start_time.trim().is_empty() {
                None
            } else {
                Some(self.sim_start_time.trim().to_owned())
            },
            time_override: self.sim_time_override,
            ionospheric_disable: self.sim_ionospheric_disable,
            tropospheric_delay: self.sim_tropospheric_delay,
            fixed_gain: self.sim_fixed_gain_enable.then_some(self.sim_fixed_gain),
            center_frequency: self.sim_center_freq,
            baseband_filter: self
                .sim_baseband_filter_enable
                .then_some(self.sim_baseband_filter),
            leap: self.sim_leap_enable.then_some((
                self.sim_leap_week,
                self.sim_leap_day,
                self.sim_leap_delta,
            )),
            ppb: self.sim_ppb,
            elevation_mask_deg: self.sim_elevation_mask,
            blocked_prns: parse_blocked_prns(&self.sim_blocked_prns),
            log_path: self.sim_log_enable.then(|| {
                if self.sim_log_path.trim().is_empty() {
                    "sim_position_log.csv".to_owned()
                } else {
                    self.sim_log_path.trim().to_owned()
                }
            }),
            output_type: self.sim_output_type.clone(),
            iq_file_path: self.sim_iq_file_path.clone(),
            portapack_c8_path: self.sim_portapack_c8_path.clone(),
            udp_addr: self.sim_udp_addr.clone(),
            tcp_port: self.sim_tcp_port,
            use_galileo: self.sim_use_galileo,
        };

        let state = std::sync::Arc::clone(&self.sim_interactive_state);
        let stop = std::sync::Arc::clone(&self.sim_interactive_stop_flag);
        let istate = std::sync::Arc::clone(&self.sim_interactive_istate);

        self.sim_interactive_thread = Some(std::thread::spawn(move || {
            crate::simulator::run_interactive(
                &rinex_path,
                lat,
                lon,
                alt,
                &settings,
                &state,
                &stop,
                istate,
            );
        }));
    }
}

/// Parse a comma-/space-separated list of PRN numbers (1–32) into a `Vec<u8>`.
fn parse_blocked_prns(s: &str) -> Vec<u8> {
    s.split(|c: char| c == ',' || c.is_whitespace())
        .filter_map(|token| token.trim().parse::<u8>().ok())
        .filter(|&prn| (1..=32).contains(&prn))
        .collect()
}

#[cfg(test)]
mod location_tests {
    use super::parse_sim_location;

    #[test]
    fn location_requires_valid_coordinates_and_finite_altitude() {
        assert_eq!(
            parse_sim_location("52", "4", "-10"),
            Some((52.0, 4.0, -10.0))
        );
        for (lat, lon, alt) in [
            ("91", "4", "0"),
            ("52", "181", "0"),
            ("52", "4", "inf"),
            ("52", "4", "abc"),
        ] {
            assert!(parse_sim_location(lat, lon, alt).is_none());
        }
    }
}
