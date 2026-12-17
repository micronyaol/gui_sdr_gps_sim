//! Downloads the newest broadcast RINEX navigation file that is available.
//!
//! Both formats walk back from today one day at a time, up to
//! `LOOKBACK_DAYS`, and stop at the first day that has a file.
//!
//! * [`RinexFormat::Gps`] (RINEX 2): CDDIS, UCSD/SOPAC, or BKG station files.
//! * [`RinexFormat::MultiGnss`] (RINEX 3): BKG, CDDIS, IBGE, or a BKG station.
//!
//! For each day, every configured source is queried concurrently. The first
//! server that has the file wins and the file is downloaded from it.
//!
//! Compressed payloads are decompressed and written to the
//! `rinex` directory under the application data root (see
//! [`crate::paths::data_root`]).

use std::{path::PathBuf, sync::Arc};

/// Progress callback `(downloaded, total)`, shared with the concurrent query tasks.
pub(crate) type ProgressFn = Arc<dyn Fn(u64, u64) + Send + Sync>;

const CDDIS_HOST: &str = "gdc.cddis.eosdis.nasa.gov";
const CDDIS_GPS_FTP_DIR: &str = "/pub/gps/data/daily";
const CDDIS_GNSS_FTP_DIR: &str = "/pub/gnss/data/daily";
const CDDIS_HTTPS_URL: &str = "https://cddis.nasa.gov/archive/gnss/data/daily";
const BKG_BRDC_URL: &str = "https://igs.bkg.bund.de/root_ftp/IGS/BRDC";
const BKG_OBS_URL: &str = "https://igs.bkg.bund.de/root_ftp/IGS/obs";
const SOPAC_URL: &str = "https://garner.ucsd.edu/pub/rinex";
const IBGE_URL: &str =
    "https://geoftp.ibge.gov.br/informacoes_sobre_posicionamento_geodesico/rbmc/dados_RINEX3";
const ESA_SFTP_HOST: &str = "gssc.esa.int";
const ESA_SFTP_PORT: u16 = 2200;
const ESA_DAILY_DIR: &str = "gnss/data/daily";
const GITHUB_MIRROR_URL: &str =
    "https://raw.githubusercontent.com/micronyaol/gui_sdr_gps_sim/rinex-data";

/// A navigation data source selectable for downloads.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RinexSource {
    CddisFtps,
    /// Retired: CDDIS HTTPS answers with the Earthdata login page. Kept so
    /// saved settings still deserialize; it is no longer queried.
    CddisHttps,
    BkgMerged,
    Ibge,
    BkgStation,
    SopacGps,
    SopacMerged,
    BkgGpsStations,
    EsaGssc,
    GithubMirror,
}

impl RinexSource {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::CddisFtps => "CDDIS (NASA) — FTPS",
            Self::CddisHttps => "CDDIS (NASA) — HTTPS (retired)",
            Self::BkgMerged => "BKG — merged",
            Self::Ibge => "IBGE — merged",
            Self::BkgStation => "BKG — ABPO station",
            Self::SopacGps => "UCSD SOPAC — merged",
            Self::SopacMerged => "UCSD SOPAC — IGS merged",
            Self::BkgGpsStations => "BKG — GPS stations",
            Self::EsaGssc => "ESA GSSC — SFTP",
            Self::GithubMirror => "GitHub mirror",
        }
    }

    pub(crate) const fn base_url(self) -> &'static str {
        match self {
            Self::CddisFtps => "ftps://gdc.cddis.eosdis.nasa.gov/pub/",
            Self::CddisHttps => CDDIS_HTTPS_URL,
            Self::BkgMerged => BKG_BRDC_URL,
            Self::Ibge => IBGE_URL,
            Self::BkgStation | Self::BkgGpsStations => BKG_OBS_URL,
            Self::SopacGps | Self::SopacMerged => SOPAC_URL,
            Self::EsaGssc => "sftp://gssc.esa.int:2200/gnss/data/daily/",
            Self::GithubMirror => GITHUB_MIRROR_URL,
        }
    }
}

pub(crate) fn gps_sources() -> Vec<RinexSource> {
    vec![
        RinexSource::GithubMirror,
        RinexSource::CddisFtps,
        RinexSource::SopacGps,
        RinexSource::BkgGpsStations,
        RinexSource::EsaGssc,
    ]
}

pub(crate) fn multi_sources() -> Vec<RinexSource> {
    vec![
        RinexSource::GithubMirror,
        RinexSource::BkgMerged,
        RinexSource::CddisFtps,
        RinexSource::Ibge,
        RinexSource::SopacMerged,
        RinexSource::BkgStation,
        RinexSource::EsaGssc,
    ]
}

/// Days to walk back from today before giving up.
const LOOKBACK_DAYS: u64 = 7;

/// Format used when downloading a broadcast navigation file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RinexFormat {
    Gps,
    #[default]
    MultiGnss,
}

/// Multi-GNSS file prefixes in order of preference: the final IGS merge, then the
/// files merged in real time during the day (which exist long before the final one).
const MULTI_GNSS_PREFIXES: [&str; 3] = ["BRDC00IGS_R", "BRDC00WRD_S", "BRDC00WRD_R"];

fn multi_gnss_name(prefix: &str, doy: u32, year: u32) -> String {
    format!("{prefix}_{year}{doy:03}0000_01D_MN.rnx")
}

fn filename(doy: u32, year: u32, format: RinexFormat) -> String {
    match format {
        RinexFormat::Gps => format!("brdc{doy:03}0.{:02}n", year % 100),
        RinexFormat::MultiGnss => multi_gnss_name(MULTI_GNSS_PREFIXES[0], doy, year),
    }
}

/// Re-exported so `crate::rinex::rinex_dir()` keeps naming the RINEX store; the
/// directory itself hangs off the shared data root in [`crate::paths`].
pub use crate::paths::rinex_dir;

/// Returns `(day_of_year, full_year)` for today in UTC.
///
/// Both values are `u32`; GPS data years are always positive so the chrono
/// `i32` year is cast safely.
pub(crate) fn today_doy_year() -> (u32, u32) {
    use chrono::{Datelike as _, Utc};
    let now = Utc::now();
    // year() returns i32 but GPS data years are always well within u32 range.
    #[expect(
        clippy::cast_sign_loss,
        reason = "GPS years are always positive; i32→u32 is safe here"
    )]
    let year = now.year() as u32;
    (now.ordinal(), year)
}

/// Find today's downloaded multi-GNSS navigation file, if available.
pub(crate) fn today_multi_gnss_path() -> Option<PathBuf> {
    let dir = rinex_dir().ok()?;
    let (doy, year) = today_doy_year();
    MULTI_GNSS_PREFIXES
        .iter()
        .map(|prefix| dir.join(multi_gnss_name(prefix, doy, year)))
        .find(|path| path.is_file())
}

/// Converts a year and day-of-year into a calendar date.
fn date_of(year: u32, doy: u32) -> Result<chrono::NaiveDate, String> {
    let y = i32::try_from(year).map_err(|e| format!("Invalid year: {e}"))?;
    chrono::NaiveDate::from_yo_opt(y, doy)
        .ok_or_else(|| format!("Invalid date: year {year}, day {doy}"))
}

/// Returns `(day_of_year, year)` for the day `back` days before `date`.
fn day_back(date: chrono::NaiveDate, back: u64) -> Result<(u32, u32), String> {
    use chrono::{Datelike as _, Days};
    let day = date
        .checked_sub_days(Days::new(back))
        .ok_or("Cannot determine earlier date")?;
    Ok((day.ordinal(), day.year().unsigned_abs()))
}

/// Builds the HTTP client used for the HTTPS download paths.
fn http_client() -> Result<reqwest::Client, String> {
    reqwest::Client::builder()
        .timeout(std::time::Duration::from_secs(60))
        .build()
        .map_err(|e| format!("HTTP client: {e}"))
}

/// Requests `url` and returns the response if the server has the file.
///
/// Only the headers are read here; the body is read by [`read_body`] once this
/// server has won the race. Returns `Ok(None)` on 404.
async fn probe_http(
    client: &reqwest::Client,
    url: &str,
) -> Result<Option<reqwest::Response>, String> {
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("HTTP request '{url}': {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let response = response
        .error_for_status()
        .map_err(|e| format!("HTTP download '{url}': {e}"))?;
    // Some mirrors answer a missing file with HTTP 200 and an HTML page. Such a
    // response must not win the race, or the whole day is wasted.
    let is_html = response
        .headers()
        .get(reqwest::header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.to_ascii_lowercase().contains("text/html"));
    if is_html {
        log::warn!("HTTP '{url}' returned an HTML page instead of a RINEX file");
        return Ok(None);
    }
    Ok(Some(response))
}

/// Reads the full body of a response that [`probe_http`] accepted.
async fn read_body(
    mut response: reqwest::Response,
    url: &str,
    progress: &ProgressFn,
) -> Result<Vec<u8>, String> {
    log::info!("Downloading RINEX from {url}");
    progress(0, 0);
    let total = response.content_length();
    let mut downloaded = 0_u64;
    if let Some(total) = total.filter(|total| *total > 0) {
        progress(0, total);
    }
    let mut body = Vec::new();
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|e| format!("HTTP read '{url}': {e}"))?
    {
        downloaded = downloaded.saturating_add(u64::try_from(chunk.len()).unwrap_or(u64::MAX));
        body.extend_from_slice(&chunk);
        if let Some(total) = total.filter(|total| *total > 0) {
            progress(downloaded.min(total), total);
        }
    }
    Ok(body)
}

/// A server that has the day's file. Its body is read only if it wins the race.
enum Found {
    Http {
        name: String,
        url: String,
        response: reqwest::Response,
    },
    Ftp {
        name: String,
        file: FtpFile,
    },
    Sftp {
        name: String,
        file: SftpFile,
    },
}

impl Found {
    fn name(&self) -> &str {
        match self {
            Self::Http { name, .. } | Self::Ftp { name, .. } | Self::Sftp { name, .. } => name,
        }
    }

    async fn read(self, progress: ProgressFn) -> Result<Vec<u8>, String> {
        match self {
            Self::Http { url, response, .. } => read_body(response, &url, &progress).await,
            Self::Ftp { file, .. } => {
                tokio::task::spawn_blocking(move || ftp_retr_gps(file, &progress))
                    .await
                    .map_err(|e| format!("FTP download task: {e}"))?
            }
            Self::Sftp { file, .. } => file.read(&progress).await,
        }
    }
}

/// Asks one server whether it has the file for `doy`/`year`.
///
/// Candidate names are tried in order, so a server's own preference is kept
/// (for example, the final IGS merge before the real-time `BRDC00WRD_*` files).
async fn query_source(
    client: &reqwest::Client,
    source: RinexSource,
    doy: u32,
    year: u32,
    format: RinexFormat,
) -> Option<Found> {
    if source == RinexSource::CddisFtps {
        return probe_ftp(doy, year, format).await;
    }
    if source == RinexSource::EsaGssc {
        return probe_sftp(doy, year, format).await;
    }
    let candidates = match format {
        RinexFormat::Gps => gps_candidates(source, doy, year),
        RinexFormat::MultiGnss => multi_candidates(source, doy, year),
    };
    for (name, url) in candidates {
        match probe_http(client, &url).await {
            Ok(Some(response)) => {
                return Some(Found::Http {
                    name,
                    url,
                    response,
                });
            }
            Ok(None) => {}
            Err(error) => log::warn!("{error}"),
        }
    }
    None
}

/// Checks CDDIS FTPS for the day's file; the session is kept for the download.
async fn probe_ftp(doy: u32, year: u32, format: RinexFormat) -> Option<Found> {
    match tokio::task::spawn_blocking(move || ftp_open(doy, year, format)).await {
        Ok(Ok(Some((name, file)))) => Some(Found::Ftp { name, file }),
        Ok(Ok(None)) => None,
        Ok(Err(error)) => {
            log::warn!("{error}");
            None
        }
        Err(error) => {
            log::warn!("FTP query task failed: {error}");
            None
        }
    }
}

/// Checks ESA GSSC over SFTP for the day's file; the session is kept for the download.
async fn probe_sftp(doy: u32, year: u32, format: RinexFormat) -> Option<Found> {
    let candidates = match format {
        RinexFormat::Gps => gps_candidates(RinexSource::EsaGssc, doy, year),
        RinexFormat::MultiGnss => multi_candidates(RinexSource::EsaGssc, doy, year),
    };
    let (sftp, ssh) = match connect_esa_sftp().await {
        Ok(connection) => connection,
        Err(error) => {
            log::warn!("{error}");
            return None;
        }
    };
    for (name, remote) in candidates {
        match sftp.metadata(&remote).await {
            Ok(attrs) => {
                let total = attrs.size.filter(|size| *size > 0);
                return Some(Found::Sftp {
                    name,
                    file: SftpFile {
                        sftp,
                        _ssh: ssh,
                        remote,
                        total,
                    },
                });
            }
            Err(error) => log::debug!("ESA GSSC '{remote}' not available: {error}"),
        }
    }
    None
}

/// SSH client handler for ESA GSSC.
struct EsaHostHandler;

impl russh::client::Handler for EsaHostHandler {
    type Error = russh::Error;

    // The host key is accepted without pinning; its fingerprint is logged so it can be checked.
    async fn check_server_key(
        &mut self,
        server_public_key: &russh::keys::PublicKeyOrCertificate,
    ) -> Result<bool, Self::Error> {
        use russh::keys::HashAlg;
        let fingerprint = match server_public_key {
            russh::keys::PublicKeyOrCertificate::PublicKey { key, .. } => {
                key.fingerprint(HashAlg::Sha256)
            }
            russh::keys::PublicKeyOrCertificate::Certificate(certificate) => {
                certificate.public_key().fingerprint(HashAlg::Sha256)
            }
        };
        log::info!("ESA GSSC host key {fingerprint}");
        Ok(true)
    }
}

/// An authenticated ESA GSSC SFTP session positioned on one day's file.
struct SftpFile {
    sftp: russh_sftp::client::SftpSession,
    /// Keeps the SSH connection open; dropping it closes the session.
    _ssh: russh::client::Handle<EsaHostHandler>,
    remote: String,
    total: Option<u64>,
}

impl SftpFile {
    async fn read(self, progress: &ProgressFn) -> Result<Vec<u8>, String> {
        use tokio::io::AsyncReadExt as _;

        let Self {
            sftp,
            _ssh,
            remote,
            total,
        } = self;
        log::info!("Downloading RINEX from ESA GSSC {remote}");
        let mut file = sftp
            .open(&remote)
            .await
            .map_err(|e| format!("SFTP open '{remote}': {e}"))?;
        if let Some(total) = total {
            progress(0, total);
        }
        let mut payload = Vec::new();
        let mut buffer = [0_u8; 16 * 1024];
        let mut downloaded = 0_u64;
        loop {
            let count = file
                .read(&mut buffer)
                .await
                .map_err(|e| format!("SFTP read '{remote}': {e}"))?;
            if count == 0 {
                break;
            }
            let Some(chunk) = buffer.get(..count) else {
                return Err("SFTP returned a byte count larger than the read buffer".to_owned());
            };
            payload.extend_from_slice(chunk);
            downloaded = downloaded.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
            if let Some(total) = total {
                progress(downloaded.min(total), total);
            }
        }
        Ok(payload)
    }
}

/// Connects to ESA GSSC over SSH and opens the SFTP subsystem as `anonymous`
/// with an empty password.
async fn connect_esa_sftp() -> Result<
    (
        russh_sftp::client::SftpSession,
        russh::client::Handle<EsaHostHandler>,
    ),
    String,
> {
    use std::{sync::Arc, time::Duration};

    use russh::client;

    let config = Arc::new(client::Config {
        inactivity_timeout: Some(Duration::from_secs(30)),
        ..client::Config::default()
    });
    let session = async {
        let mut ssh = client::connect(config, (ESA_SFTP_HOST, ESA_SFTP_PORT), EsaHostHandler)
            .await
            .map_err(|e| format!("SFTP connect '{ESA_SFTP_HOST}': {e}"))?;
        let auth = ssh
            .authenticate_password("anonymous", "")
            .await
            .map_err(|e| format!("SFTP login: {e}"))?;
        if !matches!(auth, client::AuthResult::Success) {
            return Err("ESA GSSC refused anonymous SFTP login".to_owned());
        }
        let channel = ssh
            .channel_open_session()
            .await
            .map_err(|e| format!("SFTP channel: {e}"))?;
        channel
            .request_subsystem(true, "sftp")
            .await
            .map_err(|e| format!("SFTP subsystem: {e}"))?;
        let sftp = russh_sftp::client::SftpSession::new(channel.into_stream())
            .await
            .map_err(|e| format!("SFTP session: {e}"))?;
        Ok((sftp, ssh))
    };
    match tokio::time::timeout(Duration::from_secs(30), session).await {
        Ok(result) => result,
        Err(_) => Err(format!("SFTP connect to '{ESA_SFTP_HOST}' timed out")),
    }
}

/// Queries every source for one day concurrently and returns the first one that
/// has the file, with the source that answered. Returning drops the remaining queries.
async fn race_sources(
    client: &reqwest::Client,
    sources: &[RinexSource],
    doy: u32,
    year: u32,
    format: RinexFormat,
) -> Option<(RinexSource, Found)> {
    let mut queries = tokio::task::JoinSet::new();
    for source in sources.iter().copied() {
        let client = client.clone();
        queries.spawn(async move {
            (
                source,
                query_source(&client, source, doy, year, format).await,
            )
        });
    }
    while let Some(joined) = queries.join_next().await {
        match joined {
            Ok((source, Some(found))) => {
                log::info!("{} has {}", source.name(), found.name());
                return Some((source, found));
            }
            Ok((_, None)) => {}
            Err(error) => log::warn!("RINEX query task failed: {error}"),
        }
    }
    None
}

/// Walks back from `doy`/`year` one day at a time, racing the sources for each day.
/// Downloads from the first server that has the newest file. A winner whose
/// payload is not a valid RINEX file is dropped and the remaining servers for
/// that day are raced again.
async fn download_newest(
    sources: &[RinexSource],
    doy: u32,
    year: u32,
    format: RinexFormat,
    progress: ProgressFn,
) -> Result<PathBuf, String> {
    let client = http_client()?;
    let date = date_of(year, doy)?;

    let mut last_error = None;
    for back in 0..=LOOKBACK_DAYS {
        let (day_doy, day_year) = day_back(date, back)?;
        let mut remaining = sources.to_vec();
        while let Some((source, found)) =
            race_sources(&client, &remaining, day_doy, day_year, format).await
        {
            let name = found.name().to_owned();
            match found
                .read(progress.clone())
                .await
                .and_then(|payload| decode_rinex_payload(&payload))
            {
                Ok(content) => return write_rinex(&name, &content),
                Err(error) => {
                    log::warn!("Invalid RINEX download '{name}': {error}");
                    last_error = Some(error);
                    remaining.retain(|other| *other != source);
                }
            }
        }
    }
    if let Some(error) = last_error {
        return Err(format!(
            "Downloaded file could not be fetched or decoded: {error}"
        ));
    }
    let kind = match format {
        RinexFormat::Gps => "GPS",
        RinexFormat::MultiGnss => "multi-GNSS",
    };
    Err(format!(
        "No {kind} file for {year} day {doy:03} or the {LOOKBACK_DAYS} days before it from the configured sources"
    ))
}

/// Decodes a gzip payload or accepts an uncompressed RINEX navigation file.
fn decode_rinex_payload(payload: &[u8]) -> Result<Vec<u8>, String> {
    use std::io::Read as _;

    if payload.starts_with(&[0x1f, 0x8b]) {
        let mut content = Vec::new();
        flate2::read::GzDecoder::new(payload)
            .read_to_end(&mut content)
            .map_err(|e| format!("Gzip decompress: {e}"))?;
        return Ok(content);
    }
    if payload.starts_with(&[0x1f, 0x9d]) {
        return lzw_z::decompress_slice(payload)
            .map_err(|e| format!("Unix compress decompress: {e}"));
    }
    let header: Vec<u8> = payload.iter().take(4096).copied().collect();
    if header
        .windows(b"RINEX VERSION / TYPE".len())
        .any(|window| window == b"RINEX VERSION / TYPE")
    {
        return Ok(payload.to_vec());
    }
    Err(format!(
        "Downloaded payload is neither gzip, Unix compress, nor a RINEX navigation file ({} bytes)",
        payload.len()
    ))
}

/// Writes already-decoded RINEX content as `name` into [`rinex_dir`].
fn write_rinex(name: &str, content: &[u8]) -> Result<PathBuf, String> {
    let out_path = rinex_dir()?.join(name);
    std::fs::write(&out_path, content)
        .map_err(|e| format!("Write '{}': {e}", out_path.display()))?;
    log::info!("RINEX written to {}", out_path.display());
    Ok(out_path)
}

/// Blocking GPS (RINEX 2) download — called from a `std::thread::spawn` thread.
///
/// Walks back from `doy`/`year`, racing the configured sources for each day.
pub(crate) fn blocking_download_gps(
    doy: u32,
    year: u32,
    sources: &[RinexSource],
    progress: ProgressFn,
) -> Result<PathBuf, String> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Runtime: {e}"))?;
    let result = runtime.block_on(download_newest(
        sources,
        doy,
        year,
        RinexFormat::Gps,
        progress,
    ));
    // Dropping a runtime waits for its blocking tasks, and a losing FTP probe
    // cannot be cancelled. Detach it so the result is reported at once.
    runtime.shutdown_background();
    result
}

fn gps_candidates(source: RinexSource, doy: u32, year: u32) -> Vec<(String, String)> {
    match source {
        RinexSource::SopacGps => {
            let name = format!("auto{doy:03}0.{:02}n", year % 100);
            let url = format!("{SOPAC_URL}/{year}/{doy:03}/{name}.Z");
            vec![(name, url)]
        }
        RinexSource::GithubMirror => {
            let name = format!("auto{doy:03}0.{:02}n", year % 100);
            let url = format!("{GITHUB_MIRROR_URL}/rinex2/{name}.Z");
            vec![(name, url)]
        }
        RinexSource::EsaGssc => {
            let name = filename(doy, year, RinexFormat::Gps);
            let remote = format!("{ESA_DAILY_DIR}/{year}/brdc/{name}.gz");
            vec![(name, remote)]
        }
        RinexSource::BkgGpsStations => ["bjfs", "cags", "chum", "cit1"]
            .iter()
            .map(|station| {
                let name = format!("{station}{doy:03}0.{:02}n", year % 100);
                let url = format!("{BKG_OBS_URL}/{year}/{doy:03}/{name}.gz");
                (name, url)
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// An authenticated CDDIS FTPS session positioned on one day's GPS file.
struct FtpFile {
    ftp: suppaftp::NativeTlsFtpStream,
    remote: String,
    total: Option<u64>,
}

/// Connects to CDDIS over explicit FTPS and finds the first candidate file for
/// one day (GPS or multi-GNSS). Returns the file name with the open session, or
/// `Ok(None)` when no candidate exists.
///
/// A 15-second TCP connect timeout and 30-second socket read/write timeouts
/// are set so every network operation fails cleanly instead of hanging.
fn ftp_open(doy: u32, year: u32, format: RinexFormat) -> Result<Option<(String, FtpFile)>, String> {
    use std::{net::ToSocketAddrs as _, time::Duration};

    use suppaftp::{NativeTlsConnector, NativeTlsFtpStream};

    log::info!("Connecting to CDDIS FTPS for {format:?} broadcast data");

    // Build the TLS connector — `native_tls` is re-exported by `suppaftp`.
    let native = suppaftp::native_tls::TlsConnector::new().map_err(|e| format!("TLS init: {e}"))?;
    let connector = NativeTlsConnector::from(native);

    // Resolve DNS before connecting so we can use connect_timeout.
    let addr = format!("{CDDIS_HOST}:21")
        .to_socket_addrs()
        .map_err(|e| format!("DNS resolution: {e}"))?
        .next()
        .ok_or_else(|| "DNS returned no addresses for CDDIS host".to_owned())?;

    // Establish a plain FTP connection with a 15-second timeout.
    // Using connect_timeout (not connect) prevents indefinite hangs when the
    // server drops SYN packets.
    let plain = NativeTlsFtpStream::connect_timeout(addr, Duration::from_secs(15))
        .map_err(|e| format!("FTP connect: {e}"))?
        .passive_stream_builder(|addr| {
            let stream = std::net::TcpStream::connect_timeout(&addr, Duration::from_secs(15))
                .map_err(suppaftp::FtpError::ConnectionError)?;
            stream
                .set_read_timeout(Some(Duration::from_secs(30)))
                .map_err(suppaftp::FtpError::ConnectionError)?;
            stream
                .set_write_timeout(Some(Duration::from_secs(30)))
                .map_err(suppaftp::FtpError::ConnectionError)?;
            Ok(stream)
        });

    // Set 30-second read/write timeouts at the OS socket level.  These apply
    // to both the TLS handshake and all subsequent FTP transfers.  Without
    // this, the SChannel TLS handshake on Windows can hang indefinitely while
    // performing CRL/OCSP certificate verification via WinHTTP.
    plain
        .get_ref()
        .set_read_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| format!("Set read timeout: {e}"))?;
    plain
        .get_ref()
        .set_write_timeout(Some(Duration::from_secs(30)))
        .map_err(|e| format!("Set write timeout: {e}"))?;

    let mut ftp = plain
        .into_secure(connector, CDDIS_HOST)
        .map_err(|e| format!("FTPS handshake: {e}"))?;

    // CDDIS accepts anonymous FTPS; password must be a valid-looking e-mail.
    ftp.login("anonymous", "anonymous@example.com")
        .map_err(|e| format!("FTP login: {e}"))?;
    ftp.transfer_type(suppaftp::types::FileType::Binary)
        .map_err(|e| format!("FTP binary mode: {e}"))?;

    let (dir, names) = match format {
        RinexFormat::Gps => (
            CDDIS_GPS_FTP_DIR,
            vec![filename(doy, year, RinexFormat::Gps)],
        ),
        RinexFormat::MultiGnss => (
            CDDIS_GNSS_FTP_DIR,
            MULTI_GNSS_PREFIXES
                .iter()
                .map(|prefix| multi_gnss_name(prefix, doy, year))
                .collect(),
        ),
    };
    for name in names {
        let remote = format!("{dir}/{year}/brdc/{name}.gz");
        if let Ok(size) = ftp.size(&remote) {
            let total = u64::try_from(size).ok().filter(|total| *total > 0);
            return Ok(Some((name, FtpFile { ftp, remote, total })));
        }
    }
    ftp.quit().ok();

    Ok(None)
}

/// Downloads the gzip-compressed payload of an open CDDIS session and closes it.
fn ftp_retr_gps(file: FtpFile, progress: &ProgressFn) -> Result<Vec<u8>, String> {
    let FtpFile {
        mut ftp,
        remote,
        total,
    } = file;
    if let Some(total) = total {
        progress(0, total);
    }
    let payload = ftp
        .retr(&remote, |reader| {
            let mut payload = Vec::new();
            let mut buffer = [0_u8; 16 * 1024];
            let mut downloaded = 0_u64;
            loop {
                let count = reader
                    .read(&mut buffer)
                    .map_err(suppaftp::FtpError::ConnectionError)?;
                if count == 0 {
                    break;
                }
                let Some(chunk) = buffer.get(..count) else {
                    return Err(suppaftp::FtpError::ConnectionError(std::io::Error::other(
                        "FTP returned a byte count larger than the read buffer",
                    )));
                };
                payload.extend_from_slice(chunk);
                downloaded = downloaded.saturating_add(u64::try_from(count).unwrap_or(u64::MAX));
                if let Some(total) = total {
                    progress(downloaded.min(total), total);
                }
            }
            Ok(payload)
        })
        .map_err(|e| format!("FTP download '{remote}': {e}"))?;

    ftp.quit().ok();

    Ok(payload)
}

/// Downloads the newest multi-GNSS broadcast file (GPS + Galileo, RINEX 3).
///
/// Walks back from `doy`/`year`, racing the configured sources for each day.
/// Merged sources prefer the final IGS file over the real-time files.
pub(crate) async fn download_multi_gnss(
    doy: u32,
    year: u32,
    sources: &[RinexSource],
    progress: ProgressFn,
) -> Result<PathBuf, String> {
    download_newest(sources, doy, year, RinexFormat::MultiGnss, progress).await
}

fn multi_candidates(source: RinexSource, doy: u32, year: u32) -> Vec<(String, String)> {
    match source {
        RinexSource::BkgMerged => MULTI_GNSS_PREFIXES
            .iter()
            .map(|prefix| {
                let name = multi_gnss_name(prefix, doy, year);
                let url = format!("{BKG_BRDC_URL}/{year}/{doy:03}/{name}.gz");
                (name, url)
            })
            .collect(),
        RinexSource::Ibge => {
            let name = multi_gnss_name("BRDC00IGS_R", doy, year);
            let url = format!("{IBGE_URL}/{year}/orbitas/{name}.gz");
            vec![(name, url)]
        }
        RinexSource::BkgStation => {
            let name = format!("ABPO00MDG_R_{year}{doy:03}0000_01D_MN.rnx");
            let url = format!("{BKG_OBS_URL}/{year}/{doy:03}/{name}.gz");
            vec![(name, url)]
        }
        RinexSource::SopacMerged => {
            let name = multi_gnss_name("BRDC00IGS_R", doy, year);
            let url = format!("{SOPAC_URL}/{year}/{doy:03}/{name}.gz");
            vec![(name, url)]
        }
        RinexSource::EsaGssc => MULTI_GNSS_PREFIXES
            .iter()
            .map(|prefix| {
                let name = multi_gnss_name(prefix, doy, year);
                let remote = format!("{ESA_DAILY_DIR}/{year}/brdc/{name}.gz");
                (name, remote)
            })
            .collect(),
        RinexSource::GithubMirror => MULTI_GNSS_PREFIXES
            .iter()
            .map(|prefix| {
                let name = multi_gnss_name(prefix, doy, year);
                let url = format!("{GITHUB_MIRROR_URL}/rinex3/{name}.gz");
                (name, url)
            })
            .collect(),
        RinexSource::CddisFtps
        | RinexSource::CddisHttps
        | RinexSource::SopacGps
        | RinexSource::BkgGpsStations => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RinexFormat, RinexSource, decode_rinex_payload, filename, gps_candidates, gps_sources,
        multi_candidates, multi_sources,
    };

    #[test]
    fn github_mirror_serves_both_formats_by_date() {
        let gps = gps_candidates(RinexSource::GithubMirror, 351, 2026);
        assert_eq!(gps.len(), 1);
        assert!(
            gps.iter()
                .all(|(_, url)| url.ends_with("/rinex-data/rinex2/auto3510.26n.Z"))
        );
        let multi = multi_candidates(RinexSource::GithubMirror, 351, 2026);
        assert_eq!(multi.len(), 3);
        assert!(multi.iter().take(1).all(|(_, url)| {
            url.ends_with("/rinex-data/rinex3/BRDC00IGS_R_20263510000_01D_MN.rnx.gz")
        }));
    }

    #[test]
    fn cddis_is_queried_over_ftps_without_the_login_page() {
        assert!(gps_sources().contains(&RinexSource::CddisFtps));
        assert!(multi_sources().contains(&RinexSource::CddisFtps));
        assert!(!gps_sources().contains(&RinexSource::CddisHttps));
        assert!(!multi_sources().contains(&RinexSource::CddisHttps));
        assert!(gps_candidates(RinexSource::CddisHttps, 351, 2026).is_empty());
        assert!(multi_candidates(RinexSource::CddisHttps, 351, 2026).is_empty());
    }

    #[test]
    fn gps_mirrors_use_their_archive_layouts() {
        let sopac = gps_candidates(RinexSource::SopacGps, 344, 2026);
        assert!(sopac.first().is_some_and(|(name, url)| {
            name == "auto3440.26n" && url.ends_with("/2026/344/auto3440.26n.Z")
        }));
        let bkg = gps_candidates(RinexSource::BkgGpsStations, 343, 2026);
        assert!(bkg.first().is_some_and(|(name, url)| {
            name == "bjfs3430.26n" && url.ends_with("/2026/343/bjfs3430.26n.gz")
        }));
        let esa = gps_candidates(RinexSource::EsaGssc, 340, 2026);
        assert!(esa.first().is_some_and(|(name, path)| {
            name == "brdc3400.26n" && path == "gnss/data/daily/2026/brdc/brdc3400.26n.gz"
        }));
    }

    #[test]
    fn alternate_sources_use_their_archive_layouts() {
        let ibge = multi_candidates(RinexSource::Ibge, 343, 2026);
        assert!(ibge.first().is_some_and(|(name, url)| {
            name == "BRDC00IGS_R_20263430000_01D_MN.rnx"
                && url.ends_with("/2026/orbitas/BRDC00IGS_R_20263430000_01D_MN.rnx.gz")
        }));
        let station = multi_candidates(RinexSource::BkgStation, 343, 2026);
        assert!(station.first().is_some_and(|(name, url)| {
            name == "ABPO00MDG_R_20263430000_01D_MN.rnx"
                && url.ends_with("/2026/343/ABPO00MDG_R_20263430000_01D_MN.rnx.gz")
        }));
        let sopac = multi_candidates(RinexSource::SopacMerged, 343, 2026);
        assert!(sopac.first().is_some_and(|(name, url)| {
            name == "BRDC00IGS_R_20263430000_01D_MN.rnx"
                && url.ends_with("/2026/343/BRDC00IGS_R_20263430000_01D_MN.rnx.gz")
        }));
        let esa = multi_candidates(RinexSource::EsaGssc, 340, 2026);
        assert!(esa.first().is_some_and(|(name, path)| {
            name == "BRDC00IGS_R_20263400000_01D_MN.rnx"
                && path == "gnss/data/daily/2026/brdc/BRDC00IGS_R_20263400000_01D_MN.rnx.gz"
        }));
    }

    #[test]
    fn download_names_match_format() {
        assert_eq!(filename(15, 2026, RinexFormat::Gps), "brdc0150.26n");
        assert_eq!(
            filename(15, 2026, RinexFormat::MultiGnss),
            "BRDC00IGS_R_20260150000_01D_MN.rnx"
        );
    }

    #[test]
    fn day_back_crosses_year_boundary() {
        let date = chrono::NaiveDate::from_ymd_opt(2026, 1, 2).expect("valid date");
        assert_eq!(super::day_back(date, 0), Ok((2, 2026)));
        assert_eq!(super::day_back(date, 3), Ok((364, 2025)));
    }

    #[test]
    fn rinex_payload_accepts_gzip_and_uncompressed_files() {
        use std::io::Write as _;

        let content =
            b"     3.05           NAVIGATION DATA     M                   RINEX VERSION / TYPE\n";
        assert_eq!(decode_rinex_payload(content), Ok(content.to_vec()));

        let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(content).expect("gzip input");
        let compressed = encoder.finish().expect("gzip output");
        assert_eq!(decode_rinex_payload(&compressed), Ok(content.to_vec()));
    }

    #[test]
    fn rinex_payload_rejects_non_rinex_http_errors() {
        let error = decode_rinex_payload(b"<html>not found</html>")
            .expect_err("HTML error responses are not RINEX");
        assert!(error.contains("neither gzip"));
    }
}
