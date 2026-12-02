//! Downloads the current-day GPS broadcast RINEX navigation file from CDDIS.
//!
//! The remote server is `gdc.cddis.eosdis.nasa.gov` (anonymous FTPS, port 21).
//! The synchronous FTP transfer runs inside [`tokio::task::spawn_blocking`] so
//! the UI thread stays responsive.  The compressed payload is decompressed with
//! gzip and written to the `Rinex_files` directory under the application data
//! root (see [`crate::paths::data_root`]).

use std::path::PathBuf;

const CDDIS_HOST: &str = "gdc.cddis.eosdis.nasa.gov";

/// Format used when downloading a broadcast navigation file.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum RinexFormat {
    #[default]
    Gps,
    MultiGnss,
}

fn filename(doy: u32, year: u32, format: RinexFormat) -> String {
    match format {
        RinexFormat::Gps => format!("brdc{doy:03}0.{:02}n", year % 100),
        RinexFormat::MultiGnss => format!("BRDC00IGS_R_{year}{doy:03}0000_01D_MN.rnx"),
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

/// Blocking download — called directly from a `std::thread::spawn` thread.
///
/// Connects via explicit FTPS, downloads the `.gz` file, decompresses it in
/// memory, and writes the RINEX nav file to [`rinex_dir`].
///
/// A 15-second TCP connect timeout and 30-second socket read/write timeouts
/// are set so every network operation fails cleanly instead of hanging.
pub(crate) fn blocking_download(
    doy: u32,
    year: u32,
    format: RinexFormat,
) -> Result<PathBuf, String> {
    use std::{io::Read as _, net::ToSocketAddrs as _, time::Duration};

    use flate2::read::GzDecoder;
    use suppaftp::{NativeTlsConnector, NativeTlsFtpStream};

    use chrono::Datelike as _;
    let date = chrono::NaiveDate::from_yo_opt(
        i32::try_from(year).map_err(|e| format!("Invalid year: {e}"))?,
        doy,
    )
    .ok_or_else(|| format!("Invalid date: year {year}, day {doy}"))?;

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

    let mut download_date = date;
    let (remote, filename) = loop {
        let download_year =
            u32::try_from(download_date.year()).map_err(|e| format!("Invalid year: {e}"))?;
        let filename = filename(download_date.ordinal(), download_year, format);
        let remote = format!(
            "/pub/gps/data/daily/{}/brdc/{filename}.gz",
            download_date.year()
        );
        match ftp.size(&remote) {
            Ok(_) => break (remote, filename),
            Err(suppaftp::FtpError::UnexpectedResponse(response))
                if format == RinexFormat::MultiGnss
                    && download_date == date
                    && response.status.code() == 550 =>
            {
                download_date = date.pred_opt().ok_or("Cannot determine previous date")?;
                log::info!("Today's multi-GNSS file is unavailable; trying {download_date}");
            }
            Err(e) => return Err(format!("FTP check '{remote}': {e}")),
        }
    };
    let cursor = ftp
        .retr_as_buffer(&remote)
        .map_err(|e| format!("FTP download '{remote}': {e}"))?;
    let out_path = rinex_dir()?.join(filename);

    ftp.quit().ok();

    // Decompress the .gz payload in memory.
    let mut decoder = GzDecoder::new(cursor);
    let mut content = Vec::new();
    decoder
        .read_to_end(&mut content)
        .map_err(|e| format!("Gzip decompress: {e}"))?;

    std::fs::write(&out_path, &content)
        .map_err(|e| format!("Write '{}': {e}", out_path.display()))?;

    log::info!("RINEX written to {}", out_path.display());
    Ok(out_path)
}

#[cfg(test)]
mod tests {
    use super::{RinexFormat, filename};

    #[test]
    fn download_names_match_format() {
        assert_eq!(filename(15, 2026, RinexFormat::Gps), "brdc0150.26n");
        assert_eq!(
            filename(15, 2026, RinexFormat::MultiGnss),
            "BRDC00IGS_R_20260150000_01D_MN.rnx"
        );
    }
}
