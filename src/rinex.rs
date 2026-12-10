//! Downloads the newest broadcast RINEX navigation file that is available.
//!
//! Both formats walk back from today one day at a time, up to
//! `LOOKBACK_DAYS`, and stop at the first day that has a file.
//!
//! * [`RinexFormat::Gps`] (RINEX 2): CDDIS, UCSD/SOPAC, or BKG station files.
//! * [`RinexFormat::MultiGnss`] (RINEX 3): BKG, CDDIS, IBGE, or a BKG station.
//!   Sources are tried in the configured order for each day.
//!
//! Compressed payloads are decompressed and written to the
//! `rinex` directory under the application data root (see
//! [`crate::paths::data_root`]).

use std::path::PathBuf;

const CDDIS_HOST: &str = "gdc.cddis.eosdis.nasa.gov";
const CDDIS_HTTPS_URL: &str = "https://cddis.nasa.gov/archive/gnss/data/daily";
const BKG_BRDC_URL: &str = "https://igs.bkg.bund.de/root_ftp/IGS/BRDC";
const BKG_OBS_URL: &str = "https://igs.bkg.bund.de/root_ftp/IGS/obs";
const SOPAC_URL: &str = "https://garner.ucsd.edu/pub/rinex";
const IBGE_URL: &str =
    "https://geoftp.ibge.gov.br/informacoes_sobre_posicionamento_geodesico/rbmc/dados_RINEX3";

/// A navigation data source, in user-selected priority order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RinexSource {
    CddisFtps,
    CddisHttps,
    BkgMerged,
    Ibge,
    BkgStation,
    SopacGps,
    BkgGpsStations,
}

impl RinexSource {
    pub(crate) const fn name(self) -> &'static str {
        match self {
            Self::CddisFtps => "CDDIS (NASA) — FTPS",
            Self::CddisHttps => "CDDIS (NASA) — HTTPS",
            Self::BkgMerged => "BKG — merged",
            Self::Ibge => "IBGE — merged",
            Self::BkgStation => "BKG — ABPO station",
            Self::SopacGps => "UCSD SOPAC — merged",
            Self::BkgGpsStations => "BKG — GPS stations",
        }
    }

    pub(crate) const fn base_url(self) -> &'static str {
        match self {
            Self::CddisFtps => "ftps://gdc.cddis.eosdis.nasa.gov/pub/gps/data/daily/",
            Self::CddisHttps => CDDIS_HTTPS_URL,
            Self::BkgMerged => BKG_BRDC_URL,
            Self::Ibge => IBGE_URL,
            Self::BkgStation => BKG_OBS_URL,
            Self::SopacGps => SOPAC_URL,
            Self::BkgGpsStations => BKG_OBS_URL,
        }
    }
}

pub(crate) fn gps_sources() -> Vec<RinexSource> {
    vec![
        RinexSource::CddisFtps,
        RinexSource::CddisHttps,
        RinexSource::SopacGps,
        RinexSource::BkgGpsStations,
    ]
}

pub(crate) fn multi_sources() -> Vec<RinexSource> {
    vec![
        RinexSource::BkgMerged,
        RinexSource::CddisHttps,
        RinexSource::Ibge,
        RinexSource::BkgStation,
    ]
}

/// Days to walk back from today before giving up.
const LOOKBACK_DAYS: u64 = 7;

/// Format used when downloading a broadcast navigation file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RinexFormat {
    #[default]
    Gps,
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

/// Returns the RINEX 2 navigation filename for today's broadcast ephemeris.
///
/// Format: `brdc{doy:03}0.{yr:02}n`  e.g. `brdc0670.25n`
pub fn today_rinex_filename() -> String {
    let (doy, year) = today_doy_year();
    filename(doy, year, RinexFormat::Gps)
}

/// Returns the full path to today's RINEX file inside [`rinex_dir`], or `None`
/// if the directory cannot be resolved.
pub fn today_rinex_path() -> Option<PathBuf> {
    rinex_dir().ok().map(|d| d.join(today_rinex_filename()))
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

/// GETs a `.gz` payload. Returns `Ok(None)` on 404 so callers can try the next URL.
async fn fetch_gz(
    client: &reqwest::Client,
    url: &str,
    progress: &mut impl FnMut(u64, u64),
) -> Result<Option<Vec<u8>>, String> {
    progress(0, 0);
    log::info!("Downloading RINEX from {url}");
    let response = client
        .get(url)
        .send()
        .await
        .map_err(|e| format!("HTTP request '{url}': {e}"))?;
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(None);
    }
    let mut response = response
        .error_for_status()
        .map_err(|e| format!("HTTP download '{url}': {e}"))?;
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
    Ok(Some(body))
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
/// Walks back from `doy`/`year`, trying the configured sources for each day.
pub(crate) fn blocking_download_gps(
    doy: u32,
    year: u32,
    sources: &[RinexSource],
    progress: &mut impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let date = date_of(year, doy)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("Runtime: {e}"))?;
    let client = http_client()?;

    let mut last_payload_error = None;
    for back in 0..=LOOKBACK_DAYS {
        let (day_doy, day_year) = day_back(date, back)?;
        for source in sources {
            if *source == RinexSource::CddisFtps {
                match ftp_gps_gz(day_doy, day_year, progress) {
                    Ok(payload) => match decode_rinex_payload(&payload) {
                        Ok(content) => {
                            let name = filename(day_doy, day_year, RinexFormat::Gps);
                            return write_rinex(&name, &content);
                        }
                        Err(error) => {
                            log::warn!("Invalid RINEX payload from {}: {error}", source.name());
                            last_payload_error = Some(error);
                        }
                    },
                    Err(error) => log::warn!("{error}"),
                }
                continue;
            }
            for (name, url) in gps_candidates(*source, day_doy, day_year) {
                match runtime.block_on(fetch_gz(&client, &url, progress)) {
                    Ok(Some(payload)) => match decode_rinex_payload(&payload) {
                        Ok(content) => return write_rinex(&name, &content),
                        Err(error) => {
                            log::warn!("Invalid RINEX payload from '{url}': {error}");
                            last_payload_error = Some(error);
                        }
                    },
                    Ok(None) => {}
                    Err(error) => log::warn!("{error}"),
                }
            }
        }
    }
    if let Some(error) = last_payload_error {
        return Err(format!("Downloaded file could not be decoded: {error}"));
    }
    Err(format!(
        "No GPS file for {year} day {doy:03} or the {LOOKBACK_DAYS} days before it from the configured sources"
    ))
}

fn gps_candidates(source: RinexSource, doy: u32, year: u32) -> Vec<(String, String)> {
    match source {
        RinexSource::CddisHttps => {
            let name = filename(doy, year, RinexFormat::Gps);
            let url = format!("{CDDIS_HTTPS_URL}/{year}/brdc/{name}.gz");
            vec![(name, url)]
        }
        RinexSource::SopacGps => {
            let name = format!("auto{doy:03}0.{:02}n", year % 100);
            let url = format!("{SOPAC_URL}/{year}/{doy:03}/{name}.Z");
            vec![(name, url)]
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

/// Fetches the gzip-compressed GPS broadcast file for one day over CDDIS FTPS.
///
/// Connects via explicit FTPS and returns the raw `.gz` payload.
///
/// A 15-second TCP connect timeout and 30-second socket read/write timeouts
/// are set so every network operation fails cleanly instead of hanging.
fn ftp_gps_gz(doy: u32, year: u32, progress: &mut impl FnMut(u64, u64)) -> Result<Vec<u8>, String> {
    use std::{net::ToSocketAddrs as _, time::Duration};

    use suppaftp::{NativeTlsConnector, NativeTlsFtpStream};

    progress(0, 0);
    date_of(year, doy)?;

    log::info!("Connecting to CDDIS FTPS for GPS broadcast data");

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

    let name = filename(doy, year, RinexFormat::Gps);
    let remote = format!("/pub/gps/data/daily/{year}/brdc/{name}.gz");
    let total = ftp
        .size(&remote)
        .ok()
        .and_then(|size| u64::try_from(size).ok());
    if let Some(total) = total.filter(|total| *total > 0) {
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
                if let Some(total) = total.filter(|total| *total > 0) {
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
/// Walks back from `doy`/`year`, trying the configured sources for each day.
/// Merged sources try the final IGS file before the real-time files.
pub(crate) async fn download_multi_gnss(
    doy: u32,
    year: u32,
    sources: &[RinexSource],
    progress: &mut impl FnMut(u64, u64),
) -> Result<PathBuf, String> {
    let date = date_of(year, doy)?;
    let client = http_client()?;

    let mut last_payload_error = None;
    for back in 0..=LOOKBACK_DAYS {
        let (day_doy, day_year) = day_back(date, back)?;
        for source in sources {
            for (name, url) in multi_candidates(*source, day_doy, day_year) {
                match fetch_gz(&client, &url, progress).await {
                    Ok(Some(payload)) => match decode_rinex_payload(&payload) {
                        Ok(content) => return write_rinex(&name, &content),
                        Err(error) => {
                            log::warn!("Invalid RINEX payload from '{url}': {error}");
                            last_payload_error = Some(error);
                        }
                    },
                    Ok(None) => {}
                    Err(e) => log::warn!("{e}"),
                }
            }
        }
    }
    if let Some(error) = last_payload_error {
        return Err(format!("Downloaded file could not be decoded: {error}"));
    }
    Err(format!(
        "No multi-GNSS file for {year} day {doy:03} or the {LOOKBACK_DAYS} days before it from the configured sources"
    ))
}

fn multi_candidates(source: RinexSource, doy: u32, year: u32) -> Vec<(String, String)> {
    match source {
        RinexSource::BkgMerged | RinexSource::CddisHttps => MULTI_GNSS_PREFIXES
            .iter()
            .map(|prefix| {
                let name = multi_gnss_name(prefix, doy, year);
                let url = if source == RinexSource::BkgMerged {
                    format!("{BKG_BRDC_URL}/{year}/{doy:03}/{name}.gz")
                } else {
                    format!("{CDDIS_HTTPS_URL}/{year}/brdc/{name}.gz")
                };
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
        RinexSource::CddisFtps | RinexSource::SopacGps | RinexSource::BkgGpsStations => Vec::new(),
    }
}

#[cfg(test)]
mod tests {
    use super::{
        RinexFormat, RinexSource, decode_rinex_payload, filename, gps_candidates, multi_candidates,
    };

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
