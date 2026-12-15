//! GUI SDR GPS Simulator — a desktop application for generating and
//! transmitting realistic GNSS signals through a `HackRF` One.
//!
//! The binary is a cross-platform [egui](https://github.com/emilk/egui) app; this
//! library crate holds everything behind it. Only two things are public:
//!
//! - [`MyApp`] — the eframe application, constructed by `src/main.rs`.
//! - [`gps_sim`] — the signal generator, usable on its own without any UI. See
//!   its module documentation for a worked example.
//!
//! Everything else (route building, the map widgets, RINEX download, waypoint
//! storage) is an implementation detail of the application and stays private.
//!
//! # Signal generation in one paragraph
//!
//! [`gps_sim`] reads a RINEX navigation file, picks the ephemeris a receiver
//! would hold at the scenario time, allocates a channel per visible satellite,
//! and accumulates their spreading codes and navigation messages into a single
//! interleaved 8-bit IQ stream at 1575.42 MHz. GPS L1 C/A and Galileo E1-B
//! share that carrier and can be combined into one stream. The
//! result goes to a `HackRF` One, an IQ file, or a network socket.
//!
//! # A warning worth repeating
//!
//! Transmitting GNSS signals is regulated or prohibited in most jurisdictions
//! and can interfere with safety-critical systems. Use a shielded enclosure or
//! hold the appropriate licence.

#![warn(clippy::all, rust_2018_idioms)]

pub mod gps_sim;

mod app;
mod geo;
mod import;
mod library;
mod map_plugin;
mod offline_map;
mod paths;
mod portable;
mod rinex;
mod route;
mod simulator;
mod ui;
mod updater;
mod waypoint;

pub use app::MyApp;

/// Downloads the offline base map without starting the GUI.
///
/// # Errors
/// Returns a human-readable message if tiles cannot be downloaded or stored.
pub fn download_offline_map(center: Option<(f64, f64)>) -> Result<(), String> {
    offline_map::download_blocking(center)
}

/// Installs a staged update after the running application exits.
///
/// # Errors
/// Returns an error if the old process does not exit, staged files cannot be
/// installed, or the updated application cannot be restarted.
pub fn apply_staged_update(
    executable: &std::path::Path,
    staged_executable: &std::path::Path,
    staged_map: Option<&std::path::Path>,
    exit_lock: &std::path::Path,
) -> Result<(), String> {
    updater::apply_staged_update(executable, staged_executable, staged_map, exit_lock)
}

/// Localizes the installer error title using the language received from the app
/// or the system locale when no language was supplied.
pub fn update_install_error_title(language: Option<&str>) -> &'static str {
    language
        .map_or_else(app::Language::default, app::Language::from_locale)
        .text(
            "Update installation failed",
            "Не удалось установить обновление",
        )
}

pub use portable::prepare_persistence_path;
