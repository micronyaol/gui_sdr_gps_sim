//! Application state, initialisation, and eframe integration.
//!
//! [`MyApp`] holds every field the UI reads and writes; it is serde-persisted by
//! eframe, so the field set is deliberately kept in one place.  The behaviour is
//! split across sibling modules by area - [`routes`], [`library`], [`waypoints`],
//! and [`simulation`] each add their own `impl MyApp` block.

#[cfg(debug_assertions)]
mod debug_notices;
mod library;
mod routes;
mod simulation;
mod state;
mod waypoints;

use std::{path::PathBuf, sync::mpsc, time::Instant};

use crate::{
    ui,
    waypoint::{Waypoint, WaypointEntry},
};

pub(crate) use simulation::parse_sim_location;
pub use state::{AppPage, AppStatus, RouteSource, SimTab};
pub(crate) use state::{Language, UiError};

/// Constellations detected in a selected navigation file.
pub struct RinexSelection {
    pub(crate) path: PathBuf,
    pub(crate) galileo: bool,
    pub(crate) stale: bool,
    pub(crate) initialize_constellations: bool,
}

pub enum RinexDownloadEvent {
    Progress {
        downloaded: u64,
        total: u64,
    },
    Finished {
        result: Result<PathBuf, String>,
        initialize_constellations: bool,
    },
}

fn serialize_map_memory<S>(memory: &walkers::MapMemory, serializer: S) -> Result<S::Ok, S::Error>
where
    S: serde::Serializer,
{
    let mut snapshot = memory.clone();
    if let Some(position) = snapshot.detached() {
        snapshot.center_at(position);
    }
    serde::Serialize::serialize(&snapshot, serializer)
}

fn default_map_memory() -> walkers::MapMemory {
    let mut memory = walkers::MapMemory::default();
    memory
        .set_zoom(DEFAULT_MAP_ZOOM)
        .expect("valid default map zoom");
    memory
}

const DEFAULT_MAP_ZOOM: f64 = 10.0;
const INITIAL_WORLD_MAP_ZOOM: f64 = 1.0;

fn deserialize_brouter_profile<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let profile = <String as serde::Deserialize>::deserialize(deserializer)?;
    Ok(match profile.as_str() {
        "foot-walking" | "foot-hiking" | "wheelchair" => "trekking".to_owned(),
        "cycling-regular" | "cycling-road" | "cycling-mountain" | "cycling-electric" => {
            "fastbike".to_owned()
        }
        "driving-car" | "driving-hgv" => "car-fast".to_owned(),
        _ => profile,
    })
}

fn field_present<'de, D>(deserializer: D) -> Result<bool, D::Error>
where
    D: serde::Deserializer<'de>,
{
    <serde::de::IgnoredAny as serde::Deserialize>::deserialize(deserializer)?;
    Ok(true)
}

#[derive(serde::Deserialize)]
struct LocationMigration {
    #[serde(default, deserialize_with = "field_present")]
    initial_map_location: bool,
    #[serde(default, deserialize_with = "field_present")]
    initial_map_lookup_pending: bool,
}

#[derive(Default)]
pub(crate) struct HackrfCheckState {
    pub(crate) scan_rx: Option<mpsc::Receiver<HackrfMonitorUpdate>>,
    pub(crate) monitor_rx: Option<mpsc::Receiver<HackrfMonitorUpdate>>,
    pub(crate) mode_action_rx: Option<mpsc::Receiver<Result<HackrfOperatingMode, String>>>,
    pub(crate) devices: Option<Vec<crate::gps_sim::hackrf::HackrfDeviceStatus>>,
    pub(crate) error: Option<String>,
    pub(crate) portapack_port: Option<String>,
    pub(crate) portapack_version: Option<String>,
    pub(crate) portapack_error: Option<String>,
    pub(crate) mode_action: Option<HackrfModeAction>,
    pub(crate) mode_action_target: Option<HackrfOperatingMode>,
    pub(crate) mode_action_running: bool,
    pub(crate) mode_action_sent: bool,
    pub(crate) mode_action_error: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HackrfOperatingMode {
    Checking,
    Mayhem,
    HackRf,
    NotDetected,
    Unknown,
}

impl HackrfOperatingMode {
    pub(crate) fn detect(check: &HackrfCheckState) -> Self {
        if check
            .devices
            .as_ref()
            .is_some_and(|devices| !devices.is_empty())
        {
            return Self::HackRf;
        }
        if check.portapack_port.is_some() {
            return Self::Mayhem;
        }
        if check.scan_rx.is_some()
            || (check.monitor_rx.is_some() && check.devices.is_none() && check.error.is_none())
        {
            return Self::Checking;
        }
        if check.devices.as_ref().is_some_and(Vec::is_empty) && check.error.is_none() {
            return Self::NotDetected;
        }
        Self::Unknown
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum HackrfModeAction {
    SwitchToHackRf,
    ResetHackRf,
    SwitchToPortaPack,
}

pub(crate) struct HackrfMonitorUpdate {
    devices: Result<Vec<crate::gps_sim::hackrf::HackrfDeviceStatus>, String>,
    portapack_port: Result<Option<String>, String>,
    portapack_version: Option<Result<Option<String>, String>>,
}

fn query_portapack_version(port: Option<&str>) -> Option<Result<Option<String>, String>> {
    port.map(crate::gps_sim::portapack::read_mayhem_version_with_retry)
}

fn send_hackrf_monitor_update(
    sender: &mpsc::Sender<HackrfMonitorUpdate>,
    ctx: &egui::Context,
    result: HackrfMonitorUpdate,
) {
    if sender.send(result).is_ok() {
        ctx.request_repaint();
    }
}

fn scan_hackrf_devices() -> HackrfMonitorUpdate {
    let portapack_port = crate::gps_sim::portapack::find_mayhem_console();
    let portapack_version = match &portapack_port {
        Ok(Some(port)) => query_portapack_version(Some(port)),
        Ok(None) | Err(_) => None,
    };
    HackrfMonitorUpdate {
        devices: crate::gps_sim::hackrf::HackRF::check_devices().map_err(|error| error.to_string()),
        portapack_port,
        portapack_version,
    }
}

/// Top-level application state, persisted across sessions via eframe storage.
#[derive(serde::Deserialize, serde::Serialize)]
#[serde(default)]
pub struct MyApp {
    /// Application update state and background work (not persisted).
    #[serde(skip)]
    pub(crate) update_state: crate::updater::UpdateState,
    /// Settings destination selected for the next launch.
    #[serde(skip)]
    pub(crate) portable_mode: bool,
    /// Settings destination used by eframe for the current process.
    #[serde(skip)]
    pub(crate) portable_startup_mode: bool,
    /// Error from changing or saving portable settings.
    #[serde(skip)]
    pub(crate) portable_error: Option<UiError>,
    #[serde(skip)]
    pub(crate) location_lookup: Option<mpsc::Receiver<Result<(f64, f64), String>>>,
    #[serde(skip)]
    pub(crate) location_error: Option<UiError>,
    /// Approximate first-run map center, shared by maps without saved positions.
    pub(crate) initial_map_location: Option<(f64, f64)>,
    /// Retry an unsuccessful first-run location lookup on the next launch.
    pub(crate) initial_map_lookup_pending: bool,
    /// Whether the initial window placement has been corrected.
    pub(crate) initial_window_fit_v2_done: bool,
    #[serde(skip)]
    pub(crate) initial_window_fit_started: bool,
    #[serde(skip)]
    pub(crate) restored_window_size_checked: bool,

    /// Currently visible page.
    pub current_mode: AppPage,

    /// Waypoints loaded from / saved to `waypoint.json`.
    pub waypoints: Vec<Waypoint>,
    /// Set to `true` the first time `load_waypoints()` is called this session.
    /// Guards `on_exit` so we never overwrite `waypoint.json` with default-empty data.
    #[serde(skip)]
    pub waypoints_loaded: bool,
    /// Scratch space for the add / edit waypoint form.
    pub new_waypoint: Waypoint,
    /// Filter string applied to the waypoint table (not persisted).
    #[serde(skip)]
    pub filter_text: String,
    /// Column the waypoint table is sorted by, if any (not persisted).
    #[serde(skip)]
    pub sort_column: Option<usize>,
    /// `true` = ascending order, `false` = descending.
    pub sort_ascending: bool,
    /// Index of the waypoint currently being edited, if any (not persisted).
    #[serde(skip)]
    pub editing_index: Option<usize>,

    /// Coordinate text input (`lat, lon`) for the add/edit form (not persisted).
    #[serde(skip)]
    pub new_waypoint_coords: String,
    /// Parse error from the coordinates field, cleared on success (not persisted).
    #[serde(skip)]
    pub new_waypoint_coord_error: Option<UiError>,

    /// Name used for the output files (`{route_name}.csv` / `{route_name}.geojson`).
    #[serde(skip)]
    pub route_name: String,

    /// `BRouter` routing profile (e.g. `"trekking"`, `"fastbike"`, `"car-fast"`).
    #[serde(
        alias = "ors_profile",
        deserialize_with = "deserialize_brouter_profile"
    )]
    pub brouter_profile: String,

    /// How to obtain the route `GeoJSON` (not persisted).
    #[serde(skip)]
    pub route_source: RouteSource,

    /// Path to a user-supplied `GeoJSON` route file (not persisted).
    #[serde(skip)]
    pub route_geojson_path: Option<PathBuf>,

    /// Pending file-dialog receiver for the `GeoJSON` picker (not persisted).
    #[serde(skip)]
    pub route_geojson_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,

    /// Route start coordinate (`lat, lon` as free text).
    #[serde(skip)]
    pub start: WaypointEntry,
    /// Optional intermediate waypoints.
    #[serde(skip)]
    pub viapoints: Vec<WaypointEntry>,
    /// Route end coordinate (`lat, lon` as free text).
    #[serde(skip)]
    pub end: WaypointEntry,
    /// Simulation velocity in km/h (stored as text to allow free typing).
    #[serde(skip)]
    pub velocity: String,

    /// Shared tile fetcher/cache used by the currently rendered map.
    #[serde(skip)]
    pub map_tiles: Option<walkers::HttpTiles>,
    /// Map pan/zoom state (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub map_memory: walkers::MapMemory,
    /// Most recent click on the map, pending user action (not persisted).
    #[serde(skip)]
    pub map_clicked: Option<crate::map_plugin::ClickResult>,

    /// Map pan/zoom state for the waypoint manager (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub wp_map_memory: walkers::MapMemory,
    /// Most recent click on the waypoint map (not persisted).
    #[serde(skip)]
    pub wp_map_clicked: Option<crate::map_plugin::ClickResult>,
    /// Index into `waypoints` of the currently selected table row (not persisted).
    #[serde(skip)]
    pub wp_selected_row: Option<usize>,

    /// Status of the background pipeline task (not persisted).
    #[serde(skip)]
    pub status: AppStatus,
    /// Tokio runtime used to spawn the pipeline task (not persisted).
    #[serde(skip)]
    pub rt: Option<tokio::runtime::Runtime>,
    /// Receives the pipeline result from the background task (not persisted).
    #[serde(skip)]
    pub result_rx: mpsc::Receiver<Result<usize, String>>,
    /// Sender cloned into the background task to deliver its result (not persisted).
    #[serde(skip)]
    pub result_tx: mpsc::Sender<Result<usize, String>>,

    // ── GPS Simulator ─────────────────────────────────────────────────────────
    /// Light/dark/system theme chosen in the top bar; persisted across restarts.
    #[serde(default)]
    pub theme_preference: egui::ThemePreference,
    /// Interface language chosen in the navigation panel.
    pub(crate) language: Language,
    /// App release tag whose "update available" status-bar notice the user dismissed.
    #[serde(default)]
    pub(crate) dismissed_update_tag: Option<String>,
    /// Whether the restart-to-install confirmation is open (not persisted).
    #[serde(skip)]
    pub(crate) update_install_confirm: bool,

    /// Active tab on the GPS Simulator page.
    pub sim_tab: SimTab,
    /// Most recently selected simulation mode, used while viewing settings.
    #[serde(default)]
    pub sim_last_mode: SimTab,

    /// Path to the RINEX navigation file.
    pub sim_rinex_path: Option<PathBuf>,

    /// Whether the selected RINEX file's ephemeris is more than two hours old.
    #[serde(skip)]
    pub sim_rinex_stale: Option<bool>,

    /// Download new navigation data automatically when the selected file is missing or stale.
    pub sim_rinex_auto_update: bool,

    #[serde(skip)]
    pub(crate) sim_rinex_last_check: Option<Instant>,
    #[serde(skip)]
    pub(crate) sim_rinex_last_download: Option<Instant>,

    /// Whether to show direct navigation-data source URLs.
    #[serde(skip)]
    pub sim_rinex_sources_open: bool,

    /// Pending IQ output file-dialog receiver (not persisted).
    #[serde(skip)]
    pub sim_iq_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,

    /// Pending `PortaPack` C8 output file-dialog receiver (not persisted).
    #[serde(skip)]
    pub sim_portapack_c8_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,

    /// Format selected for the next global RINEX download.
    pub sim_rinex_format: crate::rinex::RinexFormat,

    /// Ordered sources for each supported RINEX format.
    pub sim_rinex_gps_sources: Vec<crate::rinex::RinexSource>,
    pub sim_rinex_multi_sources: Vec<crate::rinex::RinexSource>,

    /// Whether constellation selection has been initialized for the saved file.
    pub sim_rinex_constellations_initialized: bool,

    /// Receives the result of background RINEX analysis.
    #[serde(skip)]
    pub sim_rinex_analysis: Option<mpsc::Receiver<Result<RinexSelection, String>>>,

    /// Path to the user-motion CSV file (not persisted).
    #[serde(skip)]
    pub sim_motion_path: Option<PathBuf>,

    /// Pending RINEX file-dialog receiver (not persisted).
    #[serde(skip)]
    pub sim_rinex_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,

    /// Pending motion-file dialog receiver (not persisted).
    #[serde(skip)]
    pub sim_motion_dialog: Option<mpsc::Receiver<Option<PathBuf>>>,

    /// `HackRF` TX VGA gain in dB (0–47).
    pub sim_txvga_gain: u16,

    /// Whether to enable the `HackRF` RF amplifier.
    pub sim_amp_enable: bool,

    /// Baseband sample rate in Hz.
    pub sim_frequency: usize,
    /// When true, the sample rate is chosen from the enabled constellations.
    pub sim_sample_rate_auto: bool,

    /// Scenario start time entered by the user.
    /// Defaults to "now"; an empty string means "use ephemeris start".
    pub sim_start_time: String,

    /// Whether to overwrite TOC/TOE in the ephemeris to the scenario start time.
    pub sim_time_override: bool,

    /// Whether to disable ionospheric delay correction.
    pub sim_ionospheric_disable: bool,

    /// Whether to add the Saastamoinen tropospheric delay (off by default).
    pub sim_tropospheric_delay: bool,

    /// Whether to use a fixed gain instead of distance-based path loss.
    pub sim_fixed_gain_enable: bool,

    /// Fixed gain value used when `sim_fixed_gain_enable` is true.
    /// `1.0` matches the C reference signal level; higher values overdrive the DAC.
    pub sim_fixed_gain: f64,

    /// RF centre frequency in Hz.
    pub sim_center_freq: u64,

    /// Whether to override the baseband filter bandwidth instead of using auto.
    pub sim_baseband_filter_enable: bool,

    /// Manual baseband filter bandwidth in Hz.
    pub sim_baseband_filter: u32,

    /// Whether to override leap second parameters.
    pub sim_leap_enable: bool,

    /// Leap second GPS week number.
    pub sim_leap_week: i32,

    /// Leap second day of week, 1–7.
    pub sim_leap_day: i32,

    /// Delta leap seconds, ±128.
    pub sim_leap_delta: i32,

    /// Shared simulation state polled by the UI (not persisted).
    #[serde(skip)]
    pub sim_state: std::sync::Arc<std::sync::Mutex<crate::simulator::SimState>>,

    /// Flag set by the UI to request the simulation to stop (not persisted).
    #[serde(skip)]
    pub sim_stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,

    /// Flag set by the UI to pause the dynamic simulation at the current route position (not persisted).
    #[serde(skip)]
    pub sim_pause_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,

    /// Handle to the simulation worker thread (not persisted).
    #[serde(skip)]
    pub sim_thread: Option<std::thread::JoinHandle<()>>,

    /// Receives the result of a background RINEX download task (not persisted).
    #[serde(skip)]
    pub sim_rinex_download: Option<mpsc::Receiver<RinexDownloadEvent>>,

    /// Human-readable error from the last failed RINEX download (not persisted).
    #[serde(skip)]
    pub sim_rinex_dl_error: Option<UiError>,

    /// Fraction downloaded, when the server reports a total size (not persisted).
    #[serde(skip)]
    pub sim_rinex_progress: Option<f32>,

    /// Receives progress of a background offline-map download (not persisted).
    #[serde(skip)]
    pub(crate) map_download: Option<mpsc::Receiver<crate::offline_map::MapDownloadEvent>>,

    /// Cancels a background offline-map download when the app exits (not persisted).
    #[serde(skip)]
    pub(crate) map_download_cancel: Option<tokio::sync::watch::Sender<bool>>,

    /// Fraction of offline-map tiles downloaded (not persisted).
    #[serde(skip)]
    pub(crate) map_progress: Option<f32>,

    /// Error from the last offline-map download (not persisted).
    #[serde(skip)]
    pub(crate) map_error: Option<UiError>,

    /// The offline map is older than six months (not persisted).
    #[serde(skip)]
    pub(crate) map_stale: bool,

    /// The startup check for a missing offline map has run (not persisted).
    #[serde(skip)]
    pub(crate) map_startup_checked: bool,

    // ── Static GPS Simulator ───────────────────────────────────────────────────
    /// Legacy saved selection, used only when migrating old settings.
    #[serde(skip_serializing)]
    pub sim_static_rinex_path: Option<PathBuf>,

    /// WGS-84 latitude in decimal degrees.
    pub sim_static_lat: String,

    /// WGS-84 longitude in decimal degrees.
    pub sim_static_lon: String,

    /// Height above WGS-84 ellipsoid in metres.
    pub sim_static_alt: String,

    /// Duration of each loop pass in seconds (not persisted).
    #[serde(skip)]
    pub sim_static_loop_duration: f64,

    /// Shared simulation state polled by the UI for the static simulator (not persisted).
    #[serde(skip)]
    pub sim_static_state: std::sync::Arc<std::sync::Mutex<crate::simulator::SimState>>,

    /// Flag set by the UI to request the static simulation to stop (not persisted).
    #[serde(skip)]
    pub sim_static_stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,

    /// Handle to the static simulation worker thread (not persisted).
    #[serde(skip)]
    pub sim_static_thread: Option<std::thread::JoinHandle<()>>,

    // ── Interactive GPS Simulator ──────────────────────────────────────────────
    /// Legacy saved selection, used only when migrating old settings.
    #[serde(skip_serializing)]
    pub sim_interactive_rinex_path: Option<std::path::PathBuf>,

    /// WGS-84 starting latitude in decimal degrees.
    pub sim_interactive_lat: String,

    /// WGS-84 starting longitude in decimal degrees.
    pub sim_interactive_lon: String,

    /// Starting height above WGS-84 ellipsoid in metres.
    pub sim_interactive_alt: String,

    /// Shared simulation state polled by the UI for the interactive simulator (not persisted).
    #[serde(skip)]
    pub sim_interactive_state: std::sync::Arc<std::sync::Mutex<crate::simulator::SimState>>,

    /// Flag set by the UI to request the interactive simulation to stop (not persisted).
    #[serde(skip)]
    pub sim_interactive_stop_flag: std::sync::Arc<std::sync::atomic::AtomicBool>,

    /// Handle to the interactive simulation worker thread (not persisted).
    #[serde(skip)]
    pub sim_interactive_thread: Option<std::thread::JoinHandle<()>>,

    /// Shared interactive state updated by egui key events and consumed by the simulator (not persisted).
    #[serde(skip)]
    pub sim_interactive_istate: std::sync::Arc<std::sync::Mutex<crate::gps_sim::InteractiveState>>,

    /// Pan/zoom state for the interactive-tab map.
    #[serde(serialize_with = "serialize_map_memory")]
    pub sim_interactive_map_memory: walkers::MapMemory,

    /// Most recent click on the interactive-tab map (not persisted).
    #[serde(skip)]
    pub sim_interactive_map_clicked: Option<crate::map_plugin::ClickResult>,

    /// Most recent interactive steering target (not persisted).
    #[serde(skip)]
    pub sim_interactive_map_target: Option<walkers::Position>,

    /// Oscillator PPB offset.
    pub sim_ppb: i32,

    /// Minimum elevation mask angle in degrees.
    pub sim_elevation_mask: f64,

    /// Space-separated or comma-separated PRNs to block, e.g. "5,12,23".
    pub sim_blocked_prns: String,

    /// Whether to write a position log file.
    pub sim_log_enable: bool,

    /// Path for the position log CSV file.
    pub sim_log_path: String,

    /// Output sink type.
    pub sim_output_type: crate::simulator::SimOutputType,

    /// Non-persisted result and worker for the Settings `HackRF` Device Check.
    #[serde(skip)]
    pub(crate) hackrf_check: HackrfCheckState,

    /// Path for IQ file output.
    pub sim_iq_file_path: String,

    /// Path for `PortaPack` C8 output.
    pub sim_portapack_c8_path: String,

    /// UDP destination address for UDP output.
    pub sim_udp_addr: String,

    /// TCP server port for TCP output.
    pub sim_tcp_port: u16,

    /// Whether to include Galileo E1-B signals in the simulation.
    /// GPS L1 C/A is always included.
    pub sim_use_galileo: bool,

    // ── Static tab waypoint picker ─────────────────────────────────────────────
    /// Index of the currently selected waypoint row on the static-tab picker (not persisted).
    #[serde(skip)]
    pub sim_static_wp_selected_row: Option<usize>,

    /// Pan/zoom state for the static-tab waypoint map.
    #[serde(serialize_with = "serialize_map_memory")]
    pub sim_static_map_memory: walkers::MapMemory,

    /// Most recent click on the static-tab waypoint map (not persisted).
    #[serde(skip)]
    pub sim_static_map_clicked: Option<crate::map_plugin::ClickResult>,

    // ── Dynamic simulator route picker ────────────────────────────────────────
    /// Index of the route selected in the Dynamic Mode library table (not persisted).
    #[serde(skip)]
    pub sim_lib_selected_row: Option<usize>,
    /// Route points loaded from the selected entry's `GeoJSON` file (not persisted).
    #[serde(skip)]
    pub sim_lib_route_points: Vec<walkers::Position>,
    /// Pan/zoom state for the Dynamic Mode route-preview map (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub sim_lib_map_memory: walkers::MapMemory,

    // ── Route Library (ManageUmfRoutes page) ──────────────────────────────────
    /// Routes loaded from `route/library.json` (not persisted).
    #[serde(skip)]
    pub library: Vec<crate::library::RouteEntry>,
    /// Whether `library` has been loaded from disk this session (not persisted).
    #[serde(skip)]
    pub library_loaded: bool,
    /// Index of the selected row in the library table (not persisted).
    #[serde(skip)]
    pub library_selected_row: Option<usize>,
    /// Route points of the currently selected library entry (not persisted).
    #[serde(skip)]
    pub lib_route_points: Vec<walkers::Position>,
    /// Pan/zoom state for the library map (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub lib_map_memory: walkers::MapMemory,

    // ── Library route editor ───────────────────────────────────────────────────
    /// Index into `library` of the route currently being edited (not persisted).
    #[serde(skip)]
    pub lib_edit_entry_idx: Option<usize>,
    /// Editable copy of the selected route's waypoints (not persisted).
    #[serde(skip)]
    pub lib_edit_points: Vec<walkers::Position>,
    /// Pan/zoom state for the route editor map (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub lib_edit_map_memory: walkers::MapMemory,

    // ── Draw Route (ManageUmfRoutes page) ─────────────────────────────────────
    /// Polyline points added by clicking on the draw-route map (not persisted).
    #[serde(skip)]
    pub draw_route_points: Vec<walkers::Position>,
    /// Pan/zoom state for the draw-route map (not persisted).
    #[serde(skip, default = "default_map_memory")]
    pub draw_map_memory: walkers::MapMemory,
    /// Most recent click on the draw-route map, pending insertion (not persisted).
    #[serde(skip)]
    pub draw_map_clicked: Option<crate::map_plugin::ClickResult>,
    /// Error from the last route import attempt (not persisted).
    #[serde(skip)]
    pub draw_route_status: Option<UiError>,
    /// Pending file-dialog receiver for `GPX`/`KML` import (not persisted).
    #[serde(skip)]
    pub draw_import_dialog: Option<std::sync::mpsc::Receiver<Option<std::path::PathBuf>>>,
    /// Path of the last successfully imported `GPX`/`KML` file (not persisted).
    #[serde(skip)]
    pub draw_import_path: Option<std::path::PathBuf>,
}

impl Default for MyApp {
    #[expect(
        clippy::too_many_lines,
        reason = "MyApp has many independent fields; splitting into sub-structs would obscure the flat serde layout"
    )]
    fn default() -> Self {
        let (result_tx, result_rx) = mpsc::channel::<Result<usize, String>>();
        Self {
            update_state: crate::updater::UpdateState::default(),
            portable_mode: false,
            portable_startup_mode: false,
            portable_error: None,
            location_lookup: None,
            location_error: None,
            initial_map_location: None,
            initial_map_lookup_pending: false,
            initial_window_fit_v2_done: false,
            initial_window_fit_started: false,
            restored_window_size_checked: false,
            current_mode: AppPage::SdrGpsSimulator,
            waypoints: Vec::new(),
            waypoints_loaded: false,
            new_waypoint: Waypoint::default(),
            filter_text: String::new(),
            sort_column: None,
            sort_ascending: true,
            editing_index: None,
            new_waypoint_coords: String::new(),
            new_waypoint_coord_error: None,
            route_name: String::new(),
            brouter_profile: "trekking".to_owned(),
            route_source: RouteSource::Brouter,
            route_geojson_path: None,
            route_geojson_dialog: None,
            start: WaypointEntry::default(),
            viapoints: Vec::new(),
            end: WaypointEntry::default(),
            velocity: "3.0".to_owned(),
            map_tiles: None,
            map_memory: default_map_memory(),
            map_clicked: None,
            wp_map_memory: default_map_memory(),
            wp_map_clicked: None,
            wp_selected_row: None,
            status: AppStatus::Idle,
            rt: Some(tokio::runtime::Runtime::new().expect("Failed to create Tokio runtime")),
            result_rx,
            result_tx,
            sim_tab: SimTab::Dynamic,
            sim_last_mode: SimTab::Dynamic,
            sim_rinex_path: crate::rinex::today_multi_gnss_path(),
            sim_rinex_stale: None,
            sim_rinex_auto_update: true,
            sim_rinex_last_check: None,
            sim_rinex_last_download: None,
            sim_rinex_sources_open: false,
            sim_iq_dialog: None,
            sim_portapack_c8_dialog: None,
            sim_rinex_format: crate::rinex::RinexFormat::default(),
            sim_rinex_gps_sources: crate::rinex::gps_sources(),
            sim_rinex_multi_sources: crate::rinex::multi_sources(),
            sim_rinex_constellations_initialized: false,
            sim_rinex_analysis: None,
            sim_motion_path: None,
            sim_rinex_dialog: None,
            sim_motion_dialog: None,
            sim_txvga_gain: 47,
            sim_amp_enable: false,
            sim_frequency: crate::simulator::GPS_SAMPLE_RATE_HZ,
            sim_sample_rate_auto: true,
            theme_preference: egui::ThemePreference::default(),
            language: Language::default(),
            dismissed_update_tag: None,
            update_install_confirm: false,
            sim_start_time: "now".to_owned(),
            sim_time_override: false,
            sim_ionospheric_disable: false,
            sim_tropospheric_delay: false,
            sim_fixed_gain_enable: false,
            sim_fixed_gain: 1.0,
            sim_center_freq: 1_575_420_000,
            sim_baseband_filter_enable: false,
            sim_baseband_filter: 1_750_000,
            sim_leap_enable: false,
            sim_leap_week: 0,
            sim_leap_day: 1,
            sim_leap_delta: 18,
            sim_state: std::sync::Arc::new(std::sync::Mutex::new(
                crate::simulator::SimState::default(),
            )),
            sim_stop_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sim_pause_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sim_thread: None,
            sim_rinex_download: None,
            sim_rinex_dl_error: None,
            sim_rinex_progress: None,
            map_download: None,
            map_download_cancel: None,
            map_progress: None,
            map_error: None,
            map_stale: false,
            map_startup_checked: false,
            sim_static_rinex_path: None,
            sim_static_lat: String::new(),
            sim_static_lon: String::new(),
            sim_static_alt: "10.0".to_owned(),
            sim_static_loop_duration: 900.0,
            sim_static_state: std::sync::Arc::new(std::sync::Mutex::new(
                crate::simulator::SimState::default(),
            )),
            sim_static_stop_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sim_static_thread: None,
            sim_interactive_rinex_path: None,
            sim_interactive_lat: String::new(),
            sim_interactive_lon: String::new(),
            sim_interactive_alt: "10.0".to_owned(),
            sim_interactive_state: std::sync::Arc::new(std::sync::Mutex::new(
                crate::simulator::SimState::default(),
            )),
            sim_interactive_stop_flag: std::sync::Arc::new(std::sync::atomic::AtomicBool::new(
                false,
            )),
            sim_interactive_thread: None,
            sim_interactive_istate: std::sync::Arc::new(std::sync::Mutex::new(
                crate::gps_sim::InteractiveState::default(),
            )),
            sim_interactive_map_memory: default_map_memory(),
            sim_interactive_map_clicked: None,
            sim_interactive_map_target: None,
            sim_ppb: 0,
            sim_elevation_mask: 0.0,
            sim_blocked_prns: String::new(),
            sim_log_enable: false,
            sim_log_path: String::new(),
            sim_output_type: crate::simulator::SimOutputType::HackRf,
            hackrf_check: HackrfCheckState::default(),
            sim_iq_file_path: "output.iq".to_owned(),
            sim_portapack_c8_path: "gps.C8".to_owned(),
            sim_udp_addr: "127.0.0.1:4567".to_owned(),
            sim_tcp_port: 4567,
            sim_use_galileo: false,
            sim_static_wp_selected_row: None,
            sim_static_map_memory: default_map_memory(),
            sim_static_map_clicked: None,
            sim_lib_selected_row: None,
            sim_lib_route_points: Vec::new(),
            sim_lib_map_memory: default_map_memory(),
            library: Vec::new(),
            library_loaded: false,
            library_selected_row: None,
            lib_route_points: Vec::new(),
            lib_map_memory: default_map_memory(),
            lib_edit_entry_idx: None,
            lib_edit_points: Vec::new(),
            lib_edit_map_memory: default_map_memory(),
            draw_route_points: Vec::new(),
            draw_map_memory: default_map_memory(),
            draw_map_clicked: None,
            draw_route_status: None,
            draw_import_dialog: None,
            draw_import_path: None,
        }
    }
}

impl MyApp {
    pub(crate) fn rescan_hackrf(&mut self) {
        if self.hackrf_check.scan_rx.is_some() {
            return;
        }

        self.hackrf_check.error = None;
        self.hackrf_check.devices = None;
        self.hackrf_check.portapack_port = None;
        self.hackrf_check.portapack_version = None;
        self.hackrf_check.portapack_error = None;
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("hackrf-device-check".to_owned())
            .spawn(move || {
                let result = scan_hackrf_devices();
                if sender.send(result).is_err() {
                    log::debug!("HackRF device-check result receiver was dropped");
                }
            }) {
            Ok(_) => self.hackrf_check.scan_rx = Some(receiver),
            Err(error) => self.hackrf_check.error = Some(error.to_string()),
        }
    }

    pub(crate) fn poll_hackrf_check(&mut self) {
        while let Some(receiver) = self.hackrf_check.monitor_rx.as_ref() {
            match receiver.try_recv() {
                Ok(update) => self.apply_hackrf_monitor_update(update),
                Err(mpsc::TryRecvError::Empty) => break,
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.hackrf_check.monitor_rx = None;
                    if self.hackrf_check.error.is_none() {
                        self.hackrf_check.error =
                            Some("HackRF USB connection monitor stopped unexpectedly".to_owned());
                    }
                    break;
                }
            }
        }

        let result = self
            .hackrf_check
            .scan_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match result {
            Some(Ok(update)) => {
                self.apply_hackrf_monitor_update(update);
                self.hackrf_check.scan_rx = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.hackrf_check.error =
                    Some("HackRF device check stopped unexpectedly".to_owned());
                self.hackrf_check.scan_rx = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }

        let result = self
            .hackrf_check
            .mode_action_rx
            .as_ref()
            .map(std::sync::mpsc::Receiver::try_recv);
        match result {
            Some(Ok(Ok(target_mode))) => {
                self.hackrf_check.mode_action_running = false;
                self.hackrf_check.mode_action_sent = true;
                self.hackrf_check.mode_action_target = Some(target_mode);
                self.hackrf_check.mode_action_rx = None;
                if HackrfOperatingMode::detect(&self.hackrf_check) == target_mode {
                    self.hackrf_check.mode_action = None;
                    self.hackrf_check.mode_action_target = None;
                    self.hackrf_check.mode_action_sent = false;
                }
            }
            Some(Ok(Err(error))) => {
                self.hackrf_check.mode_action_running = false;
                self.hackrf_check.mode_action = None;
                self.hackrf_check.mode_action_target = None;
                self.hackrf_check.mode_action_error = Some(error);
                self.hackrf_check.mode_action_rx = None;
            }
            Some(Err(mpsc::TryRecvError::Disconnected)) => {
                self.hackrf_check.mode_action_running = false;
                self.hackrf_check.mode_action = None;
                self.hackrf_check.mode_action_target = None;
                self.hackrf_check.mode_action_error =
                    Some("HackRF mode action worker stopped unexpectedly".to_owned());
                self.hackrf_check.mode_action_rx = None;
            }
            Some(Err(mpsc::TryRecvError::Empty)) | None => {}
        }
    }

    fn apply_hackrf_monitor_update(&mut self, update: HackrfMonitorUpdate) {
        match update.devices {
            Ok(devices) => {
                self.hackrf_check.devices = Some(devices);
                self.hackrf_check.error = None;
            }
            Err(error) => {
                self.hackrf_check.devices = None;
                self.hackrf_check.error = Some(error);
            }
        }
        match update.portapack_port {
            Ok(port) => {
                self.hackrf_check.portapack_port = port;
                self.hackrf_check.portapack_error = None;
            }
            Err(error) => {
                self.hackrf_check.portapack_port = None;
                self.hackrf_check.portapack_error = Some(error);
            }
        }
        if let Some(version) = update.portapack_version {
            match version {
                Ok(version) => {
                    self.hackrf_check.portapack_version = version;
                    self.hackrf_check.portapack_error = None;
                }
                Err(error) => self.hackrf_check.portapack_error = Some(error),
            }
        } else if self.hackrf_check.portapack_port.is_none() {
            self.hackrf_check.portapack_version = None;
            self.hackrf_check.portapack_error = None;
        }
        if self.hackrf_check.mode_action_sent
            && self.hackrf_check.mode_action_target
                == Some(HackrfOperatingMode::detect(&self.hackrf_check))
        {
            self.hackrf_check.mode_action = None;
            self.hackrf_check.mode_action_target = None;
            self.hackrf_check.mode_action_sent = false;
        }
    }

    pub(crate) fn start_hackrf_mode_action(
        &mut self,
        action: HackrfModeAction,
        ctx: egui::Context,
    ) {
        if self.hackrf_check.mode_action_rx.is_some() {
            return;
        }
        if !self.can_start_hackrf_mode_action(action) {
            self.hackrf_check.mode_action_error =
                Some("The device mode changed; rescan and try again".to_owned());
            self.rescan_hackrf();
            return;
        }
        self.hackrf_check.mode_action_error = None;
        self.hackrf_check.mode_action = Some(action);
        self.hackrf_check.mode_action_target = None;
        self.hackrf_check.mode_action_running = true;
        self.hackrf_check.mode_action_sent = false;
        let port_name = self.hackrf_check.portapack_port.clone();
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("hackrf-mode-action".to_owned())
            .spawn(move || {
                let result = match action {
                    HackrfModeAction::SwitchToHackRf => port_name
                        .map_or_else(
                            || Err("PortaPack Mayhem console is no longer available".to_owned()),
                            |port_name| {
                                crate::gps_sim::portapack::switch_to_hackrf_mode(&port_name)
                            },
                        )
                        .map(|()| HackrfOperatingMode::HackRf),
                    HackrfModeAction::ResetHackRf => {
                        crate::gps_sim::portapack::reset_back_to_hackrf_mode()
                            .map(|()| HackrfOperatingMode::HackRf)
                    }
                    HackrfModeAction::SwitchToPortaPack => {
                        crate::gps_sim::portapack::switch_to_portapack()
                            .map(|()| HackrfOperatingMode::Mayhem)
                    }
                };
                if sender.send(result).is_ok() {
                    ctx.request_repaint();
                } else {
                    log::debug!("HackRF mode-action result receiver was dropped");
                }
            }) {
            Ok(_) => self.hackrf_check.mode_action_rx = Some(receiver),
            Err(error) => {
                self.hackrf_check.mode_action_running = false;
                self.hackrf_check.mode_action = None;
                self.hackrf_check.mode_action_target = None;
                self.hackrf_check.mode_action_error = Some(error.to_string());
            }
        }
    }

    fn can_start_hackrf_mode_action(&self, action: HackrfModeAction) -> bool {
        match HackrfOperatingMode::detect(&self.hackrf_check) {
            HackrfOperatingMode::Mayhem => action == HackrfModeAction::SwitchToHackRf,
            HackrfOperatingMode::HackRf => matches!(
                action,
                HackrfModeAction::ResetHackRf | HackrfModeAction::SwitchToPortaPack
            ),
            HackrfOperatingMode::Checking
            | HackrfOperatingMode::NotDetected
            | HackrfOperatingMode::Unknown => false,
        }
    }

    fn start_hackrf_monitor(&mut self, ctx: egui::Context) {
        let (sender, receiver) = mpsc::channel();
        match std::thread::Builder::new()
            .name("hackrf-usb-monitor".to_owned())
            .spawn(move || {
                use futures_lite::StreamExt as _;

                let mut watch = match nusb::watch_devices() {
                    Ok(watch) => watch,
                    Err(error) => {
                        send_hackrf_monitor_update(
                            &sender,
                            &ctx,
                            HackrfMonitorUpdate {
                                devices: Err(format!("Could not monitor USB devices: {error}")),
                                ..scan_hackrf_devices()
                            },
                        );
                        return;
                    }
                };

                let initial = scan_hackrf_devices();
                send_hackrf_monitor_update(&sender, &ctx, initial);

                futures_lite::future::block_on(async {
                    while let Some(event) = watch.next().await {
                        let is_hackrf_connection = match &event {
                            nusb::hotplug::HotplugEvent::Connected(info) => {
                                info.vendor_id() == 0x1D50
                                    && matches!(info.product_id(), 0x6089 | 0x6018)
                            }
                            nusb::hotplug::HotplugEvent::Disconnected(_) => true,
                        };
                        if !is_hackrf_connection {
                            continue;
                        }

                        if matches!(&event, nusb::hotplug::HotplugEvent::Connected(_)) {
                            std::thread::sleep(std::time::Duration::from_millis(250));
                        }
                        let result = scan_hackrf_devices();
                        send_hackrf_monitor_update(&sender, &ctx, result);
                    }
                });
            }) {
            Ok(_) => self.hackrf_check.monitor_rx = Some(receiver),
            Err(error) => self.hackrf_check.error = Some(error.to_string()),
        }
    }

    fn runtime(&self) -> &tokio::runtime::Runtime {
        self.rt.as_ref().expect("runtime is available until exit")
    }

    /// Sample rate used for a simulation run: the Auto rate (3 MHz GPS-only,
    /// 5 MHz with Galileo) or the manually selected rate.
    pub fn effective_sample_rate(&self) -> usize {
        if !self.sim_sample_rate_auto {
            self.sim_frequency
        } else if self.sim_use_galileo {
            crate::simulator::GALILEO_SAMPLE_RATE_HZ
        } else {
            crate::simulator::GPS_SAMPLE_RATE_HZ
        }
    }

    /// Called once by eframe before the first frame.
    /// Restores persisted state when available.
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        ui::fonts::install_fonts(&cc.egui_ctx);
        let first_run = cc
            .storage
            .and_then(|storage| storage.get_string(eframe::APP_KEY))
            .is_none();
        let mut app: Self = if let Some(storage) = cc.storage {
            eframe::get_value(storage, eframe::APP_KEY).unwrap_or_default()
        } else {
            Self::default()
        };
        let failed_old_lookup = cc
            .storage
            .and_then(|storage| eframe::get_value::<LocationMigration>(storage, eframe::APP_KEY))
            .is_some_and(|state| state.initial_map_location && !state.initial_map_lookup_pending)
            && app.initial_map_location.is_none();
        match crate::portable::enabled() {
            Ok(enabled) => {
                app.portable_mode = enabled;
                app.portable_startup_mode = enabled;
            }
            Err(error) => {
                log::error!("{error}");
                app.portable_error = Some(UiError::diagnostic(
                    error,
                    "Не удалось определить переносной режим",
                ));
            }
        }
        if first_run || failed_old_lookup {
            app.initial_map_lookup_pending = true;
        }
        if app.initial_map_lookup_pending {
            app.initialize_world_map_view();
            let (tx, rx) = mpsc::channel();
            let ctx = cc.egui_ctx.clone();
            app.runtime().spawn(async move {
                let result = lookup_ip_location().await;
                if tx.send(result).is_ok() {
                    ctx.request_repaint();
                }
            });
            app.location_lookup = Some(rx);
        } else if let Some((lat, lon)) = app.initial_map_location {
            app.initialize_map_centers(walkers::lat_lon(lat, lon), false);
        }
        app.migrate_rinex_selection();
        // CDDIS HTTPS is retired (login page); drop it from saved lists.
        app.sim_rinex_gps_sources
            .retain(|source| *source != crate::rinex::RinexSource::CddisHttps);
        app.sim_rinex_multi_sources
            .retain(|source| *source != crate::rinex::RinexSource::CddisHttps);
        for source in crate::rinex::gps_sources() {
            if !app.sim_rinex_gps_sources.contains(&source) {
                app.sim_rinex_gps_sources.push(source);
            }
        }
        for source in crate::rinex::multi_sources() {
            if !app.sim_rinex_multi_sources.contains(&source) {
                app.sim_rinex_multi_sources.push(source);
            }
        }
        app.clear_missing_rinex();
        if let Some(path) = app.sim_rinex_path.clone() {
            app.analyze_rinex(path, !app.sim_rinex_constellations_initialized);
        } else {
            app.sim_rinex_stale = Some(true);
        }
        let current_mode = app.current_mode;
        crate::ui::chrome::navigate(&mut app, current_mode);
        app.update_state.start_check();
        #[cfg(debug_assertions)]
        debug_notices::apply_from_env(&mut app);
        app.start_hackrf_monitor(cc.egui_ctx.clone());
        app
    }

    /// Starts downloading (or refreshing) the offline base map around the
    /// current map view.
    pub(crate) fn download_offline_map(&mut self, refresh: bool, automatic: bool) {
        let center = if automatic
            && self.initial_map_lookup_pending
            && self.initial_map_location.is_none()
        {
            None
        } else {
            [&self.sim_static_map_memory, &self.map_memory]
                .into_iter()
                .find_map(walkers::MapMemory::detached)
                .map(|position| (position.y(), position.x()))
                .or(self.initial_map_location)
        };
        self.map_error = None;
        self.map_progress = None;
        let (download, cancel) = crate::offline_map::start_download(center, refresh, automatic);
        self.map_download = Some(download);
        self.map_download_cancel = Some(cancel);
    }

    pub(crate) fn initialize_world_map_view(&mut self) {
        let world_center = walkers::lat_lon(0.0, 0.0);
        for memory in [
            &mut self.map_memory,
            &mut self.wp_map_memory,
            &mut self.draw_map_memory,
            &mut self.lib_map_memory,
            &mut self.lib_edit_map_memory,
            &mut self.sim_lib_map_memory,
            &mut self.sim_static_map_memory,
            &mut self.sim_interactive_map_memory,
        ] {
            memory.center_at(world_center);
            memory.set_zoom(INITIAL_WORLD_MAP_ZOOM).unwrap_or_default();
        }
    }

    pub(crate) fn initialize_lookup_map_view(&mut self, position: walkers::Position) {
        for memory in [
            &mut self.map_memory,
            &mut self.wp_map_memory,
            &mut self.draw_map_memory,
            &mut self.lib_map_memory,
            &mut self.lib_edit_map_memory,
            &mut self.sim_lib_map_memory,
            &mut self.sim_static_map_memory,
            &mut self.sim_interactive_map_memory,
        ] {
            memory.center_at(position);
            memory.set_zoom(DEFAULT_MAP_ZOOM).unwrap_or_default();
        }
    }

    pub(crate) fn initialize_map_centers(
        &mut self,
        position: walkers::Position,
        include_sim: bool,
    ) {
        for memory in [
            &mut self.map_memory,
            &mut self.wp_map_memory,
            &mut self.draw_map_memory,
            &mut self.lib_map_memory,
            &mut self.lib_edit_map_memory,
            &mut self.sim_lib_map_memory,
        ] {
            if memory.detached().is_none() {
                memory.center_at(position);
            }
        }
        if include_sim {
            for memory in [
                &mut self.sim_static_map_memory,
                &mut self.sim_interactive_map_memory,
            ] {
                if memory.detached().is_none() {
                    memory.center_at(position);
                }
            }
        }
    }

    fn migrate_rinex_selection(&mut self) {
        let legacy = match self.sim_tab {
            SimTab::Static => self.sim_static_rinex_path.take(),
            SimTab::Interactive => self.sim_interactive_rinex_path.take(),
            SimTab::Dynamic | SimTab::Settings => None,
        };
        if let Some(path) = legacy {
            self.sim_rinex_path = Some(path);
            self.sim_rinex_constellations_initialized = false;
        }
        self.sim_static_rinex_path = None;
        self.sim_interactive_rinex_path = None;
    }
}

async fn lookup_ip_location() -> Result<(f64, f64), String> {
    #[derive(serde::Deserialize)]
    struct Location {
        success: bool,
        latitude: f64,
        longitude: f64,
    }

    let client = reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(10))
        .build()
        .map_err(|error| error.to_string())?;
    let location: Location = client
        .get("https://ipwho.is/")
        .send()
        .await
        .and_then(reqwest::Response::error_for_status)
        .map_err(|error| error.to_string())?
        .json()
        .await
        .map_err(|error| error.to_string())?;
    if !location.success
        || !(-90.0..=90.0).contains(&location.latitude)
        || !(-180.0..=180.0).contains(&location.longitude)
    {
        return Err("IP location service returned invalid coordinates".to_owned());
    }
    Ok((location.latitude, location.longitude))
}

impl eframe::App for MyApp {
    /// Persists app state before shutdown.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        eframe::set_value(storage, eframe::APP_KEY, self);
        if self.portable_mode != self.portable_startup_mode
            && let Err(error) = crate::portable::save_settings(self, self.portable_mode)
        {
            log::error!("{error}");
            self.portable_error =
                Some(UiError::diagnostic(error, "Не удалось сохранить настройки"));
        }
    }

    /// Auto-saves waypoints to `waypoint.json` on exit, but only if the
    /// `ManageWaypoints` page was visited this session (guarded by `waypoints_loaded`).
    fn on_exit(&mut self) {
        if let Some(cancel) = self.map_download_cancel.take() {
            cancel.send_replace(true);
        }
        for stop in [
            &self.sim_stop_flag,
            &self.sim_static_stop_flag,
            &self.sim_interactive_stop_flag,
        ] {
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        crate::ui::dispose_map_tiles(&mut self.map_tiles);
        if let Some(runtime) = self.rt.take() {
            runtime.shutdown_background();
        }
        if self.waypoints_loaded {
            self.save_waypoints();
        }
    }

    /// Called every frame to render the UI.
    fn ui(&mut self, root_ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        ui::update(self, root_ui);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        AppPage, HackrfCheckState, HackrfModeAction, HackrfMonitorUpdate, HackrfOperatingMode,
        Language, MyApp, RinexDownloadEvent, SimTab,
    };
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    #[test]
    fn hackrf_operating_mode_classifies_every_device_state() {
        let mut check = HackrfCheckState::default();
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::Unknown
        );

        let (_sender, receiver) = std::sync::mpsc::channel();
        check.monitor_rx = Some(receiver);
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::Checking
        );

        check.monitor_rx = None;
        check.devices = Some(Vec::new());
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::NotDetected
        );

        check.portapack_port = Some("COM9".to_owned());
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::Mayhem
        );

        check.devices = Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
            firmware_version: None,
            error: Some("access denied".to_owned()),
        }]);
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::HackRf
        );

        check.portapack_port = None;
        check.devices = None;
        check.error = Some("USB enumeration failed".to_owned());
        assert_eq!(
            HackrfOperatingMode::detect(&check),
            HackrfOperatingMode::Unknown
        );
    }

    #[test]
    fn hackrf_mode_actions_match_only_the_detected_mode() {
        let mut app = MyApp::default();
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToHackRf));
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::ResetHackRf));
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToPortaPack));
        app.hackrf_check.devices = Some(Vec::new());
        app.hackrf_check.portapack_port = Some("COM9".to_owned());
        assert!(app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToHackRf));
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::ResetHackRf));

        app.hackrf_check.devices = Some(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
            firmware_version: Some("v2.4.0".to_owned()),
            error: None,
        }]);
        assert!(app.can_start_hackrf_mode_action(HackrfModeAction::ResetHackRf));
        assert!(app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToPortaPack));
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToHackRf));
        app.hackrf_check.devices = Some(Vec::new());
        app.hackrf_check.portapack_port = Some("COM9".to_owned());
        assert!(!app.can_start_hackrf_mode_action(HackrfModeAction::SwitchToPortaPack));
    }

    #[test]
    fn mode_action_waits_for_monitor_to_confirm_the_target_mode() {
        let mut app = MyApp::default();
        let (sender, receiver) = std::sync::mpsc::channel();
        app.hackrf_check.mode_action_rx = Some(receiver);
        app.hackrf_check.mode_action = Some(HackrfModeAction::SwitchToHackRf);
        app.hackrf_check.devices = Some(Vec::new());
        app.hackrf_check.portapack_port = Some("COM9".to_owned());
        sender
            .send(Ok(HackrfOperatingMode::HackRf))
            .expect("send completed mode action");

        app.poll_hackrf_check();
        assert!(app.hackrf_check.mode_action_sent);
        assert_eq!(
            app.hackrf_check.mode_action_target,
            Some(HackrfOperatingMode::HackRf)
        );

        app.apply_hackrf_monitor_update(HackrfMonitorUpdate {
            devices: Ok(vec![crate::gps_sim::hackrf::HackrfDeviceStatus {
                firmware_version: Some("v2.4.0".to_owned()),
                error: None,
            }]),
            portapack_port: Ok(None),
            portapack_version: None,
        });
        assert!(!app.hackrf_check.mode_action_sent);
        assert_eq!(app.hackrf_check.mode_action, None);
    }

    #[test]
    fn shutdown_stops_simulations_and_does_not_wait_for_blocking_runtime_tasks()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut app = MyApp::default();
        let (started_tx, started_rx) = std::sync::mpsc::channel();
        let (release_tx, release_rx) = std::sync::mpsc::channel();
        app.runtime().spawn_blocking(move || {
            started_tx.send(()).expect("signal start");
            release_rx.recv().expect("release blocking task");
        });
        started_rx.recv_timeout(Duration::from_secs(5))?;

        let (done_tx, done_rx) = std::sync::mpsc::channel();
        let stop_flags = [
            app.sim_stop_flag.clone(),
            app.sim_static_stop_flag.clone(),
            app.sim_interactive_stop_flag.clone(),
        ];
        let thread = std::thread::spawn(move || {
            eframe::App::on_exit(&mut app);
            done_tx.send(()).expect("signal shutdown");
        });
        let finished = done_rx.recv_timeout(Duration::from_secs(2));
        release_tx.send(())?;
        thread.join().map_err(|_panic| "shutdown thread panicked")?;
        finished?;
        assert!(
            stop_flags
                .iter()
                .all(|flag| flag.load(std::sync::atomic::Ordering::Relaxed))
        );
        Ok(())
    }

    #[test]
    fn rinex_auto_update_rechecks_selected_file_even_during_download_backoff()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("navigation.rnx");
        let header = format!(
            "{:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\nG01 2020 01 01 00 00 00\n",
            "     3.04           N: GNSS NAV DATA    M", ""
        );
        let write_nav = |toe: crate::gps_sim::types::GpsTime| {
            let mut fields = [0.0; 28];
            fields[8] = toe.sec;
            fields[18] = f64::from(toe.week);
            let mut data = header.clone();
            for row in fields.chunks_exact(4) {
                data.push_str("    ");
                for field in row {
                    data.push_str(&format!("{field:19.12E}"));
                }
                data.push('\n');
            }
            std::fs::write(&path, data)
        };
        write_nav(crate::gps_sim::types::GpsTime { week: 0, sec: 0.0 })?;
        let now = Instant::now();
        let mut app = MyApp {
            sim_rinex_auto_update: true,
            sim_rinex_path: Some(path.clone()),
            sim_rinex_stale: Some(false),
            sim_rinex_last_check: Some(now),
            sim_rinex_multi_sources: Vec::new(),
            ..MyApp::default()
        };

        assert_eq!(
            app.poll_rinex_auto_update(now + Duration::from_secs(299)),
            Some(Duration::from_secs(1))
        );
        assert!(!app.rinex_busy());
        app.poll_rinex_auto_update(now + Duration::from_secs(300));
        assert!(app.sim_rinex_download.is_none());
        let selection = app
            .sim_rinex_analysis
            .take()
            .ok_or("freshness recheck did not start")?
            .recv_timeout(Duration::from_secs(10))?
            .map_err(std::io::Error::other)?;
        assert!(selection.stale);
        assert!(!selection.initialize_constellations);
        app.apply_rinex_selection(selection);
        app.poll_rinex_auto_update(now + Duration::from_secs(300));
        let event = app
            .sim_rinex_download
            .take()
            .ok_or("download did not start after stale data was detected")?
            .recv_timeout(Duration::from_secs(10))?;
        assert!(matches!(
            event,
            RinexDownloadEvent::Finished {
                result: Err(_),
                initialize_constellations: false,
            }
        ));
        write_nav(crate::gps_sim::current_gps_time())?;
        assert_eq!(
            app.poll_rinex_auto_update(now + Duration::from_secs(599)),
            Some(Duration::from_secs(1))
        );
        app.poll_rinex_auto_update(now + Duration::from_secs(600));
        let selection = app
            .sim_rinex_analysis
            .take()
            .ok_or("stale file was not rechecked during download backoff")?
            .recv_timeout(Duration::from_secs(10))?
            .map_err(std::io::Error::other)?;
        assert_eq!(selection.path, path);
        assert!(!selection.stale);
        app.apply_rinex_selection(selection);
        assert_eq!(
            app.poll_rinex_auto_update(now + Duration::from_secs(600)),
            Some(Duration::from_secs(300))
        );
        assert!(app.sim_rinex_download.is_none());
        Ok(())
    }

    #[test]
    fn rinex_auto_update_is_opt_in_defers_while_busy_and_backs_off_after_failure()
    -> Result<(), Box<dyn std::error::Error>> {
        let now = Instant::now();
        assert!(MyApp::default().sim_rinex_auto_update);
        let mut app = MyApp {
            sim_rinex_path: None,
            sim_rinex_auto_update: false,
            sim_rinex_multi_sources: Vec::new(), // Exercise the worker without network requests.
            ..MyApp::default()
        };
        assert_eq!(app.poll_rinex_auto_update(now), None);
        assert!(!app.rinex_busy());

        app.sim_rinex_auto_update = true;
        let (_tx, rx) = std::sync::mpsc::channel();
        app.sim_rinex_dialog = Some(rx);
        assert_eq!(app.poll_rinex_auto_update(now), None);
        assert!(app.sim_rinex_download.is_none());

        app.sim_rinex_dialog = None;
        app.poll_rinex_auto_update(now);
        let event = app
            .sim_rinex_download
            .take()
            .ok_or("download did not start for missing data")?
            .recv_timeout(Duration::from_secs(10))?;
        assert!(matches!(
            event,
            RinexDownloadEvent::Finished { result: Err(_), .. }
        ));
        // The UI poll records a failed download as an error; the retry interval depends on it.
        app.sim_rinex_dl_error = Some(crate::app::UiError::new("failed", "не удалось"));
        assert_eq!(
            app.poll_rinex_auto_update(now + Duration::from_secs(899)),
            Some(Duration::from_secs(1))
        );
        assert!(!app.rinex_busy());
        Ok(())
    }

    #[test]
    fn stale_file_after_successful_download_waits_before_redownloading()
    -> Result<(), Box<dyn std::error::Error>> {
        let now = Instant::now();
        let mut app = MyApp {
            sim_rinex_auto_update: true,
            sim_rinex_path: Some(PathBuf::from("stale.rnx")),
            sim_rinex_stale: Some(true),
            // Future timestamp keeps the analysis check from firing during the test.
            sim_rinex_last_check: Some(now + Duration::from_secs(3600)),
            sim_rinex_last_download: Some(now),
            sim_rinex_multi_sources: Vec::new(), // Exercise the worker without network requests.
            ..MyApp::default()
        };
        assert_eq!(
            app.poll_rinex_auto_update(now + Duration::from_secs(15 * 60)),
            Some(Duration::from_secs(5 * 60))
        );
        assert!(app.sim_rinex_download.is_none());
        app.poll_rinex_auto_update(now + Duration::from_secs(60 * 60));
        app.sim_rinex_download
            .take()
            .ok_or("refresh download did not start after the refresh interval")?;
        Ok(())
    }

    #[test]
    fn missing_selected_rinex_is_cleared() -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("navigation.rnx");
        std::fs::write(&path, "navigation data")?;
        let mut app = MyApp {
            sim_rinex_path: Some(path.clone()),
            sim_rinex_constellations_initialized: true,
            ..MyApp::default()
        };
        app.clear_missing_rinex();
        assert_eq!(app.sim_rinex_path.as_ref(), Some(&path));
        std::fs::remove_file(path)?;
        app.clear_missing_rinex();
        assert!(app.sim_rinex_path.is_none());
        assert_eq!(app.sim_rinex_stale, Some(true));
        assert!(!app.sim_rinex_constellations_initialized);
        Ok(())
    }

    #[test]
    fn simulation_selections_survive_restart() -> Result<(), Box<dyn std::error::Error>> {
        let app = MyApp {
            current_mode: AppPage::ManageWaypoints,
            sim_tab: SimTab::Interactive,
            sim_rinex_path: Some(PathBuf::from("dynamic.nav")),
            sim_rinex_format: crate::rinex::RinexFormat::MultiGnss,
            sim_rinex_auto_update: true,
            sim_static_lat: "13.72".to_owned(),
            sim_static_lon: "100.55".to_owned(),
            sim_static_alt: "2".to_owned(),
            sim_interactive_lat: "52.37".to_owned(),
            sim_interactive_lon: "4.89".to_owned(),
            sim_interactive_alt: "5".to_owned(),
            sim_frequency: 1_250_000,
            sim_start_time: "2026/12/03,12:34:56".to_owned(),
            ..MyApp::default()
        };
        let restored: MyApp = serde_json::from_str(&serde_json::to_string(&app)?)?;
        assert_eq!(restored.current_mode, AppPage::ManageWaypoints);
        assert_eq!(restored.sim_tab, SimTab::Interactive);
        assert_eq!(restored.sim_rinex_path, app.sim_rinex_path);
        assert!(restored.sim_rinex_auto_update);
        assert_eq!(
            restored.sim_rinex_format,
            crate::rinex::RinexFormat::MultiGnss
        );
        assert_eq!(restored.sim_static_lat, app.sim_static_lat);
        assert_eq!(restored.sim_static_lon, app.sim_static_lon);
        assert_eq!(restored.sim_static_alt, app.sim_static_alt);
        assert_eq!(restored.sim_interactive_lat, app.sim_interactive_lat);
        assert_eq!(restored.sim_interactive_lon, app.sim_interactive_lon);
        assert_eq!(restored.sim_interactive_alt, app.sim_interactive_alt);
        assert_eq!(restored.sim_frequency, 1_250_000);
        assert_eq!(restored.sim_start_time, "2026/12/03,12:34:56");
        Ok(())
    }

    #[test]
    fn settings_survive_restart() -> Result<(), Box<dyn std::error::Error>> {
        let app = MyApp {
            sim_txvga_gain: 12,
            sim_amp_enable: true,
            sim_frequency: 4_000_000,
            sim_start_time: "now".into(),
            sim_time_override: true,
            sim_ionospheric_disable: true,
            sim_tropospheric_delay: false,
            sim_fixed_gain_enable: true,
            sim_fixed_gain: 2.0,
            sim_center_freq: 1_500_000_000,
            sim_baseband_filter_enable: true,
            sim_baseband_filter: 2_500_000,
            sim_leap_enable: true,
            sim_leap_week: 2300,
            sim_leap_day: 4,
            sim_leap_delta: 19,
            sim_ppb: 10,
            sim_elevation_mask: 15.0,
            sim_blocked_prns: "5,12".into(),
            sim_log_enable: true,
            sim_log_path: "position.csv".into(),
            sim_output_type: crate::simulator::SimOutputType::IqFile,
            sim_iq_file_path: "capture.iq".into(),
            sim_portapack_c8_path: "capture.C8".into(),
            sim_udp_addr: "127.0.0.1:1234".into(),
            sim_tcp_port: 4321,
            sim_use_galileo: true,
            sim_rinex_constellations_initialized: true,
            ..MyApp::default()
        };
        let expected = serde_json::to_value(&app)?;
        let restored: MyApp = serde_json::from_value(expected.clone())?;
        let actual = serde_json::to_value(&restored)?;
        for field in [
            "sim_txvga_gain",
            "sim_amp_enable",
            "sim_frequency",
            "sim_start_time",
            "sim_time_override",
            "sim_ionospheric_disable",
            "sim_tropospheric_delay",
            "sim_fixed_gain_enable",
            "sim_fixed_gain",
            "sim_center_freq",
            "sim_baseband_filter_enable",
            "sim_baseband_filter",
            "sim_leap_enable",
            "sim_leap_week",
            "sim_leap_day",
            "sim_leap_delta",
            "sim_ppb",
            "sim_elevation_mask",
            "sim_blocked_prns",
            "sim_log_enable",
            "sim_log_path",
            "sim_output_type",
            "sim_iq_file_path",
            "sim_portapack_c8_path",
            "sim_udp_addr",
            "sim_tcp_port",
            "sim_use_galileo",
            "sim_rinex_constellations_initialized",
        ] {
            assert!(expected.get(field).is_some(), "{field} not serialized");
            assert_eq!(expected.get(field), actual.get(field), "{field}");
        }
        Ok(())
    }

    #[test]
    fn selecting_rinex_detects_constellations_and_preserves_manual_choices_on_restart()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = tempfile::tempdir()?;
        let mut app = MyApp::default();
        for (systems, expected) in [
            (&["G01", "C01", "E01"][..], true),
            (&["G01", "E01"][..], true),
            (&["G01"][..], false),
        ] {
            let mut data = format!(
                "{:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\n",
                "     3.04           N: GNSS NAV DATA    M", ""
            );
            for satellite in systems {
                data.push_str(&format!("{satellite} 2026 01 01 00 00 00\n"));
                for line in 0..7 {
                    // Orbit line 5 holds the Galileo data-source word (I/NAV).
                    let source = if line == 4 { 513.0 } else { 0.0 };
                    data.push_str(&format!("    {:19.12E}{:19.12E}\n", 0.0, source));
                }
            }
            let path = dir.path().join("navigation.rnx");
            std::fs::write(&path, data)?;
            app.analyze_rinex(path.clone(), true);
            let result = app
                .sim_rinex_analysis
                .take()
                .ok_or("missing receiver")?
                .recv_timeout(std::time::Duration::from_secs(10))?
                .map_err(std::io::Error::other)?;
            assert_eq!(result.galileo, expected);
            app.apply_rinex_selection(result);
            assert_eq!(app.sim_rinex_path.as_ref(), Some(&path));
        }
        app.sim_use_galileo = true;
        let restored: MyApp = serde_json::from_str(&serde_json::to_string(&app)?)?;
        assert!(restored.sim_rinex_constellations_initialized);
        assert!(restored.sim_use_galileo);

        app.analyze_rinex(dir.path().join("missing.rnx"), true);
        let error = app
            .sim_rinex_analysis
            .take()
            .ok_or("missing receiver")?
            .recv_timeout(std::time::Duration::from_secs(10))?;
        assert!(error.is_err());
        assert_eq!(app.sim_rinex_path, restored.sim_rinex_path);
        Ok(())
    }

    #[test]
    fn auto_sample_rate_follows_constellations() {
        let mut app = MyApp::default();
        assert!(app.sim_sample_rate_auto);
        assert_eq!(app.effective_sample_rate(), 3_000_000);
        app.sim_use_galileo = true;
        assert_eq!(app.effective_sample_rate(), 5_000_000);
        app.sim_sample_rate_auto = false;
        app.sim_frequency = 8_000_000;
        assert_eq!(app.effective_sample_rate(), 8_000_000);
    }

    #[test]
    fn portapack_sink_uses_the_shared_auto_and_manual_sample_rate() {
        let mut app = MyApp {
            sim_output_type: crate::simulator::SimOutputType::PortaPackC8,
            ..MyApp::default()
        };
        assert_eq!(app.effective_sample_rate(), 3_000_000);
        app.sim_use_galileo = true;
        assert_eq!(app.effective_sample_rate(), 5_000_000);
        app.sim_sample_rate_auto = false;
        app.sim_frequency = 2_600_000;
        assert_eq!(app.effective_sample_rate(), 2_600_000);
    }

    #[test]
    fn legacy_rinex_selection_follows_simulator_tab() -> Result<(), Box<dyn std::error::Error>> {
        let mut app: MyApp = serde_json::from_str(
            r#"{"sim_tab":"Static","sim_rinex_path":"dynamic.nav","sim_static_rinex_path":"static.nav"}"#,
        )?;
        app.migrate_rinex_selection();
        assert_eq!(app.sim_rinex_path, Some(PathBuf::from("static.nav")));
        assert!(!serde_json::to_string(&app)?.contains("sim_static_rinex_path"));
        Ok(())
    }

    #[test]
    fn old_saved_state_remains_compatible() -> Result<(), Box<dyn std::error::Error>> {
        let restored: MyApp = serde_json::from_str("{}")?;
        assert_eq!(restored.language, Language::default());
        assert_eq!(restored.current_mode, AppPage::SdrGpsSimulator);
        assert_eq!(restored.sim_tab, SimTab::Dynamic);
        assert_eq!(restored.sim_static_alt, "10.0");
        assert_eq!(restored.sim_interactive_alt, "10.0");
        assert_eq!(restored.sim_frequency, crate::simulator::GPS_SAMPLE_RATE_HZ);
        assert_eq!(restored.sim_start_time, "now");
        assert_eq!(restored.sim_static_loop_duration, 900.0);
        Ok(())
    }

    #[test]
    fn russian_language_and_theme_survive_restart() -> Result<(), Box<dyn std::error::Error>> {
        let app = MyApp {
            language: Language::Russian,
            theme_preference: egui::ThemePreference::Dark,
            ..MyApp::default()
        };
        let restored: MyApp = serde_json::from_str(&serde_json::to_string(&app)?)?;
        assert_eq!(restored.language, Language::Russian);
        assert_eq!(restored.theme_preference, egui::ThemePreference::Dark);
        Ok(())
    }

    #[test]
    fn legacy_ors_profile_is_mapped_to_brouter() -> Result<(), Box<dyn std::error::Error>> {
        let restored: MyApp = serde_json::from_str(r#"{"ors_profile":"cycling-road"}"#)?;
        assert_eq!(restored.brouter_profile, "fastbike");
        Ok(())
    }

    #[test]
    fn simulation_map_views_survive_restart() -> Result<(), Box<dyn std::error::Error>> {
        let mut app = MyApp::default();
        let static_center = walkers::lat_lon(13.72, 100.55);
        let interactive_center = walkers::lat_lon(52.37, 4.89);
        app.sim_static_map_memory.center_at(static_center);
        app.sim_static_map_memory.set_zoom(14.0)?;
        app.sim_interactive_map_memory.center_at(interactive_center);
        app.sim_interactive_map_memory.set_zoom(9.0)?;
        let restored: MyApp = serde_json::from_str(&serde_json::to_string(&app)?)?;
        let static_restored = restored
            .sim_static_map_memory
            .detached()
            .ok_or("missing static center")?;
        approx::assert_abs_diff_eq!(static_restored.x(), static_center.x(), epsilon = 1e-9);
        approx::assert_abs_diff_eq!(static_restored.y(), static_center.y(), epsilon = 1e-9);
        assert_eq!(restored.sim_static_map_memory.zoom(), 14.0);
        let interactive_restored = restored
            .sim_interactive_map_memory
            .detached()
            .ok_or("missing interactive center")?;
        approx::assert_abs_diff_eq!(
            interactive_restored.x(),
            interactive_center.x(),
            epsilon = 1e-9
        );
        approx::assert_abs_diff_eq!(
            interactive_restored.y(),
            interactive_center.y(),
            epsilon = 1e-9
        );
        assert_eq!(restored.sim_interactive_map_memory.zoom(), 9.0);
        Ok(())
    }

    #[test]
    fn world_map_fallback_centers_all_maps_at_world_zoom() {
        let mut app = MyApp::default();
        app.initialize_world_map_view();
        for memory in [
            &app.map_memory,
            &app.wp_map_memory,
            &app.draw_map_memory,
            &app.lib_map_memory,
            &app.lib_edit_map_memory,
            &app.sim_lib_map_memory,
            &app.sim_static_map_memory,
            &app.sim_interactive_map_memory,
        ] {
            let center = memory.detached().expect("world view has a center");
            assert_eq!(center.x(), 0.0);
            assert_eq!(center.y(), 0.0);
            assert_eq!(memory.zoom(), super::INITIAL_WORLD_MAP_ZOOM);
        }
    }

    #[test]
    fn location_lookup_view_uses_detected_location_and_default_zoom() {
        let mut app = MyApp::default();
        let position = walkers::lat_lon(52.52, 13.405);
        app.initialize_lookup_map_view(position);
        let center = app.map_memory.detached().expect("map has a center");
        approx::assert_abs_diff_eq!(center.x(), position.x(), epsilon = 1e-9);
        approx::assert_abs_diff_eq!(center.y(), position.y(), epsilon = 1e-9);
        assert_eq!(app.map_memory.zoom(), super::DEFAULT_MAP_ZOOM);
    }
}
