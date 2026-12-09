//! RINEX navigation file parser.
//!
//! Supports RINEX 2.x (`.n`) and RINEX 3.x (`.rnx`) formats, with optional
//! transparent gzip decompression for `.gz` files.
//!
//! # What is parsed
//! - **Header**: ionospheric correction coefficients (α, β), UTC parameters,
//!   leap seconds.
//! - **Data records**: GPS and Galileo satellite ephemeris
//!   (one record = 8 lines per SV in RINEX 3 multi-GNSS files).
//!
//! # Ephemeris grouping
//! Records are grouped into chronological hourly sets, regardless of file order.
//! Multiple records for the same satellite in an hour occupy separate sets so
//! the simulator can select the appropriate ephemeris for its start time.
//!
//! Unsupported systems (GLONASS, SBAS, ...) are skipped.

use flate2::read::GzDecoder;
use std::collections::BTreeMap;
use std::io::{self, BufRead};

use super::error::SimError;
use super::types::{Constellation, Ephemeris, GalUtc, GpsTime, IonoUtc, UtcDate};

// ── Public data types ─────────────────────────────────────────────────────────

/// Parsed navigation data from a RINEX file.
///
/// GPS ephemerides are in `gps`, indexed as `gps[set][prn - 1]`.
/// Galileo ephemerides are in `galileo`, indexed as `galileo[set][prn - 1]` (up to 36 SVs).
///
/// The legacy `eph` field mirrors `gps` for backward compatibility with existing code
/// that uses `nav.eph`.
#[derive(Debug, Clone)]
pub struct NavData {
    /// GPS ephemeris sets, each covering approximately one hour.
    /// Indexed as `gps[set][prn - 1]` (PRNs 1–32).
    pub gps: Vec<[Ephemeris; 32]>,
    /// Galileo ephemeris sets. Indexed as `galileo[set][prn - 1]` (PRNs 1–36).
    pub galileo: Vec<[Ephemeris; 36]>,
    /// Ionospheric and UTC parameters from the header.
    pub iono: IonoUtc,
    /// Galileo iono, GST–UTC and GGTO parameters from the header (zero if absent).
    pub gal_utc: GalUtc,
    /// Number of loaded GPS ephemeris sets (= `gps.len()`).
    pub count: usize,
}

impl NavData {
    /// Compatibility accessor: borrow GPS ephemeris sets as a slice.
    ///
    /// This mirrors the pre-multi-constellation `nav.eph` field so that
    /// existing call sites do not need immediate changes.
    pub fn eph(&self) -> &[[Ephemeris; 32]] {
        &self.gps
    }
}

// ── Entry point ───────────────────────────────────────────────────────────────

/// Load a RINEX 2 or 3 navigation file (GPS, Galileo).
///
/// If `path` ends in `.gz`, the file is transparently decompressed with
/// `flate2`.
///
/// # Errors
/// - [`SimError::Io`] — file not found or read failure.
/// - [`SimError::Rinex`] — malformed content.
/// - [`SimError::NoEphemeris`] — file contained no usable records.
pub fn load(path: &str) -> Result<NavData, SimError> {
    let file = std::fs::File::open(path)?;
    let reader: Box<dyn BufRead> = if path.ends_with(".gz") {
        Box::new(io::BufReader::new(GzDecoder::new(file)))
    } else {
        Box::new(io::BufReader::new(file))
    };
    parse(reader)
}

// ── Parser ────────────────────────────────────────────────────────────────────

#[expect(
    clippy::too_many_lines,
    reason = "RINEX parser necessarily handles many format variants and two constellations in one pass"
)]
#[expect(
    clippy::while_let_loop,
    reason = "named break 'records inside inner loop prevents conversion to while-let"
)]
#[expect(
    clippy::manual_let_else,
    reason = "break/continue targets prevent let-else refactoring here"
)]
#[expect(
    clippy::field_reassign_with_default,
    reason = "Ephemeris is populated field-by-field from parsed arrays; struct literal would be unwieldy"
)]
#[expect(
    clippy::indexing_slicing,
    reason = "fields[n] guarded by nf<28; current_set[prn-1] guarded by prn range checks; nums indexed after len check"
)]
fn parse(reader: Box<dyn BufRead>) -> Result<NavData, SimError> {
    let mut lines = reader.lines();
    let mut iono = IonoUtc::default();
    let mut gal_utc = GalUtc::default();
    let mut version = 2.0_f64;
    // Bitmask tracking which header groups have been found:
    //   0x1 = ION ALPHA  0x2 = ION BETA  0x4 = UTC params
    let mut flags = 0u8;

    // ── Header section ───────────────────────────────────────────────────────
    loop {
        let line = read_line(&mut lines)?;
        let label = line.get(60..).map(str::trim).unwrap_or("");

        if label.starts_with("RINEX VERSION / TYPE") {
            version = line[0..9].trim().parse::<f64>().unwrap_or(2.0);
        } else if label.starts_with("ION ALPHA")
            || (label.starts_with("IONOSPHERIC CORR") && line.contains("GPSA"))
        {
            let start = if version >= 3.0 { 5 } else { 2 };
            iono.alpha = parse_iono_floats(&line, start);
            flags |= 0x1;
        } else if label.starts_with("ION BETA")
            || (label.starts_with("IONOSPHERIC CORR") && line.contains("GPSB"))
        {
            let start = if version >= 3.0 { 5 } else { 2 };
            iono.beta = parse_iono_floats(&line, start);
            flags |= 0x2;
        } else if label.starts_with("DELTA-UTC")
            || (label.starts_with("TIME SYSTEM CORR") && line.contains("GPUT"))
        {
            // RINEX 2: fields start at field index 3; RINEX 3: at 5.
            let off = if version >= 3.0 { 5 * 19 } else { 3 * 19 };
            iono.a0 = parse_f64_field(&line, off, 19);
            iono.a1 = parse_f64_field(&line, off + 19, 19);
            iono.tot = line
                .get(off + 38..off + 57)
                .unwrap_or("")
                .trim()
                .parse()
                .unwrap_or(0);
            iono.wnt = line
                .get(off + 57..)
                .unwrap_or("")
                .trim()
                .parse()
                .unwrap_or(0);
            flags |= 0x4;
        } else if label.starts_with("IONOSPHERIC CORR") && line.contains("GAL") {
            gal_utc.ai = std::array::from_fn(|i| parse_f64_field(&line, 5 + i * 12, 12));
        } else if label.starts_with("TIME SYSTEM CORR")
            && (line.contains("GAUT") || line.contains("GAGP"))
        {
            let a0 = parse_f64_field(&line, 5, 17);
            let a1 = parse_f64_field(&line, 22, 16);
            let t_ref = line.get(38..45).unwrap_or("").trim().parse().unwrap_or(0);
            let wn_ref = line.get(45..50).unwrap_or("").trim().parse().unwrap_or(0);
            if line.contains("GAUT") {
                (gal_utc.a0, gal_utc.a1, gal_utc.tot, gal_utc.wnt) = (a0, a1, t_ref, wn_ref);
            } else {
                (gal_utc.a0g, gal_utc.a1g, gal_utc.t0g, gal_utc.wn0g) = (a0, a1, t_ref, wn_ref);
            }
        } else if label.starts_with("LEAP SECONDS") {
            iono.dtls = line[0..6].trim().parse().unwrap_or(0);
        } else if label.starts_with("END OF HEADER") {
            break;
        }
    }
    // All three groups must be present for iono to be valid.
    if flags == 0x7 {
        iono.valid = true;
    }

    // ── Data section ─────────────────────────────────────────────────────────
    let mut gps_sets = BTreeMap::new();
    let mut gal_sets = BTreeMap::new();
    let mut gal_seen = std::collections::BTreeSet::new();

    'records: loop {
        // Read the first line of the next satellite record.
        let line = match read_line(&mut lines) {
            Ok(l) => l,
            Err(_) => break,
        };
        if line.trim().is_empty() {
            continue;
        }

        // Determine constellation, PRN, and data-column offset.
        let (constellation, prn, col0): (Constellation, usize, usize) = if version >= 3.0 {
            // RINEX 3: first char is constellation, then 2-digit PRN.
            let first = line.chars().next().unwrap_or(' ');
            match first {
                'G' => {
                    let p = line[1..3].trim().parse::<usize>().unwrap_or(0);
                    (Constellation::Gps, p, 4)
                }
                'E' => {
                    let p = line[1..3].trim().parse::<usize>().unwrap_or(0);
                    (Constellation::Galileo, p, 4)
                }
                // Unsupported constellations (GLONASS, SBAS, BeiDou, ...) are
                // skipped line by line: their continuation lines are indented, so
                // they fall here too. Counting lines instead breaks because the
                // GLONASS record is 4 lines in RINEX 3.04 and 5 in 3.05, and a
                // miscount swallows the GPS records that follow.
                _ => continue,
            }
        } else {
            // RINEX 2: GPS only, 2-digit PRN at column 0.
            let p = line[0..2].trim().parse::<usize>().unwrap_or(0);
            (Constellation::Gps, p, 3)
        };

        // Validate PRN range per constellation.
        let max_prn = match constellation {
            Constellation::Gps => 32,
            Constellation::Galileo => 36,
        };
        if prn == 0 || prn > max_prn {
            continue;
        }

        // Parse epoch and SV clock polynomial from line 1.
        let date = match parse_epoch(&line, col0) {
            Ok(d) => d,
            Err(_) => continue,
        };

        let t = date.to_gps();

        let af0 = parse_f64_field(&line, col0 + 19, 19);
        let af1 = parse_f64_field(&line, col0 + 38, 19);
        let af2 = parse_f64_field(&line, col0 + 57, 19);

        // Lines 2–8: 7 broadcast orbit lines, 4 fields × 19 chars each.
        let dc = if version >= 3.0 { 4 } else { 3 }; // data-column start
        let mut fields = [0.0_f64; 28];
        let mut nf = 0usize;
        for _ in 0..7 {
            let l = match read_line(&mut lines) {
                Ok(l) => l,
                Err(_) => break 'records,
            };
            for j in 0..4 {
                if nf < 28 {
                    fields[nf] = parse_f64_field(&l, dc + j * 19, 19);
                    nf += 1;
                }
            }
        }
        if nf < 24 {
            continue; // incomplete record — skip
        }

        // Build ephemeris struct (field layout identical for GPS/Galileo).
        let mut e = Ephemeris::default();
        e.valid = true;
        e.constellation = constellation;
        e.iode = fields[0] as i32;
        e.crs = fields[1];
        e.deltan = fields[2];
        e.m0 = fields[3];
        e.cuc = fields[4];
        e.ecc = fields[5];
        e.cus = fields[6];
        e.sqrta = fields[7];
        // TOE: seconds field from fields[8]; week from fields[18].
        e.toe = GpsTime {
            week: fields[18] as i32,
            sec: fields[8],
        };
        e.cic = fields[9];
        e.omg0 = fields[10];
        e.cis = fields[11];
        e.inc0 = fields[12];
        e.crc = fields[13];
        e.aop = fields[14];
        e.omgdot = fields[15];
        e.idot = fields[16];
        e.fit = if nf > 25 { fields[25] } else { 0.0 };
        match constellation {
            Constellation::Gps => {
                e.sva = fields[20] as i32;
                e.svh = fields[21] as i32;
                // IS-GPS-200 §20.3.3.3.1.4: SVH ∈ (0, 32) must have bit 5 set.
                if e.svh > 0 && e.svh < 32 {
                    e.svh += 32;
                }
                e.tgd = fields[22];
                e.iodc = fields[23] as i32;
            }
            Constellation::Galileo => {
                // Data-source bits: 0 = I/NAV E1-B, 2 = I/NAV E5b-I. F/NAV-only
                // records (E5a) carry a different clock and are not usable here.
                if (fields[17] as i32) & 0x5 == 0 {
                    continue;
                }
                e.sisa = fields[20];
                e.svh = fields[21] as i32; // raw health bits, no GPS-style munging
                e.bgda = fields[22]; // BGD(E1,E5a)
                e.tgd = fields[23]; // BGD(E1,E5b): applies to single-frequency E1
                let key = (prn, e.iode, e.toe.week, e.toe.sec as i64, t.sec as i64);
                if !gal_seen.insert(key) {
                    continue;
                }
            }
        }
        e.af0 = af0;
        e.af1 = af1;
        e.af2 = af2;
        e.toc = t;

        match constellation {
            Constellation::Gps => insert_ephemeris::<32>(&mut gps_sets, prn - 1, e),
            Constellation::Galileo => insert_ephemeris::<36>(&mut gal_sets, prn - 1, e),
        }
    }

    let gps_sets: Vec<_> = gps_sets.into_values().flatten().collect();
    let gal_sets: Vec<_> = gal_sets.into_values().flatten().collect();
    let gps_count = gps_sets.len();
    let gal_count = gal_sets.len();

    // At least one constellation must have data.
    if gps_count == 0 && gal_count == 0 {
        return Err(SimError::NoEphemeris);
    }

    log::debug!("RINEX loaded: {gps_count} GPS sets, {gal_count} Galileo sets",);

    Ok(NavData {
        count: gps_count,
        gps: gps_sets,
        galileo: gal_sets,
        iono,
        gal_utc,
    })
}

// ── Low-level helpers ─────────────────────────────────────────────────────────

#[expect(
    clippy::indexing_slicing,
    reason = "PRN is validated for each constellation"
)]
fn insert_ephemeris<const N: usize>(
    sets: &mut BTreeMap<(i32, i32), Vec<[Ephemeris; N]>>,
    index: usize,
    eph: Ephemeris,
) {
    let hour = (eph.toc.sec / 3_600.0).floor() as i32;
    let bucket = sets.entry((eph.toc.week, hour)).or_default();
    if let Some(slot) = bucket
        .iter_mut()
        .map(|set| &mut set[index])
        .find(|slot| !slot.valid)
    {
        *slot = eph;
    } else {
        let mut set = [Ephemeris::default(); N];
        set[index] = eph;
        bucket.push(set);
    }
}

/// Read the next line from the iterator, returning `UnexpectedEof` at end.
fn read_line(lines: &mut impl Iterator<Item = io::Result<String>>) -> io::Result<String> {
    match lines.next() {
        Some(Ok(l)) => Ok(l),
        Some(Err(e)) => Err(e),
        None => Err(io::Error::new(io::ErrorKind::UnexpectedEof, "EOF")),
    }
}

/// Extract and parse a Fortran `f64` field at byte offset `off` with width `w`.
///
/// RINEX uses Fortran exponential notation (`D` exponent marker); replace with
/// `E` before standard Rust `f64` parsing.
fn parse_f64_field(line: &str, off: usize, w: usize) -> f64 {
    line.get(off..off + w)
        .map(|s| {
            s.trim()
                .replace(['D', 'd'], "E")
                .parse::<f64>()
                .unwrap_or(0.0)
        })
        .unwrap_or(0.0)
}

/// Parse four Klobuchar iono float fields from a header line.
///
/// `start_field` is the zero-based field index; each field is 12 characters.
fn parse_iono_floats(line: &str, start_field: usize) -> [f64; 4] {
    std::array::from_fn(|i| parse_f64_field(line, start_field + i * 12, 12))
}

/// Parse the satellite epoch date/time from the first line of a data record.
#[expect(
    clippy::indexing_slicing,
    reason = "nums indexed 0..5; guarded by len() >= 6 check above"
)]
fn parse_epoch(line: &str, col0: usize) -> Result<UtcDate, SimError> {
    let s = line.get(col0..col0 + 19).unwrap_or("");
    let nums: Vec<f64> = s
        .split_whitespace()
        .take(6)
        .map(|x| x.parse().unwrap_or(0.0))
        .collect();
    if nums.len() < 6 {
        return Err(SimError::Rinex(format!(
            "bad epoch in: '{}'",
            &line[..line.len().min(40)]
        )));
    }
    // Two-digit year: ≥80 → 19xx, <80 → 20xx (RINEX 2 convention).
    let year = {
        let y = nums[0] as i32;
        if (80..100).contains(&y) {
            y + 1900
        } else if y < 100 {
            y + 2000
        } else {
            y
        }
    };
    Ok(UtcDate {
        year,
        month: nums[1] as u8,
        day: nums[2] as u8,
        hour: nums[3] as u8,
        min: nums[4] as u8,
        sec: nums[5],
    })
}

#[cfg(test)]
mod tests {
    use super::parse;
    use crate::gps_sim::types::UtcDate;
    use std::io::Cursor;

    #[test]
    fn satellite_ordered_records_preserve_all_ephemerides() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut data = format!(
            "{:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\n",
            "     3.04           N: GNSS NAV DATA    M", ""
        );
        for satellite in ["G01", "G02", "E01", "E02", "C01", "C02"] {
            for hour in 0..15 {
                for minute in [0, 30] {
                    data.push_str(&format!(
                        "{satellite} 2026 01 01 {hour:02} {minute:02} 00{:19.12E}{:19.12E}{:19.12E}\n",
                        0.0, 0.0, 0.0
                    ));
                    for line in 0..7 {
                        // Orbit line 5 holds the Galileo data-source word (I/NAV).
                        let source = if line == 4 { 513.0 } else { 0.0 };
                        data.push_str(&format!(
                            "    {:19.12E}{:19.12E}{:19.12E}{:19.12E}\n",
                            0.0, source, 0.0, 0.0
                        ));
                    }
                }
            }
        }
        let nav = parse(Box::new(Cursor::new(data)))?;
        for index in 0..2 {
            assert_eq!(
                nav.gps
                    .iter()
                    .filter(|set| set.get(index).is_some_and(|e| e.valid))
                    .count(),
                30
            );
            assert_eq!(
                nav.galileo
                    .iter()
                    .filter(|set| set.get(index).is_some_and(|e| e.valid))
                    .count(),
                30
            );
        }
        Ok(())
    }

    #[test]
    fn mixed_rinex_preserves_records_after_glonass_and_calendar_time()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut data = format!(
            "{:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\n",
            "     3.04           N: GNSS NAV DATA    M", ""
        );
        data.push_str("R01 2026 01 01 00 00 00 0.000000000000E+00\n");
        data.push_str("    0\n    0\n    0\n");
        for satellite in ["C01", "G01", "E01"] {
            data.push_str(&format!(
                "{satellite} 2026 01 01 00 00 00{:19.12E}{:19.12E}{:19.12E}\n",
                -1.0, 0.0, 0.0
            ));
            for line in 0..7 {
                let source = if line == 4 { 513.0 } else { 0.0 };
                data.push_str(&format!(
                    "    {:19.12E}{:19.12E}{:19.12E}{:19.12E}\n",
                    0.0, source, 0.0, 0.0
                ));
            }
        }
        let nav = parse(Box::new(Cursor::new(data)))?;
        let gps = nav
            .gps
            .first()
            .and_then(|set| set.first())
            .ok_or("missing GPS")?;
        let galileo = nav
            .galileo
            .first()
            .and_then(|set| set.first())
            .ok_or("missing Galileo")?;
        assert!(gps.valid);
        assert!(galileo.valid);
        let gps_epoch = UtcDate {
            year: 2026,
            month: 1,
            day: 1,
            hour: 0,
            min: 0,
            sec: 0.0,
        }
        .to_gps();
        assert_eq!(gps.toc.week, gps_epoch.week);
        assert_eq!(gps.toc.sec, gps_epoch.sec);
        assert_eq!(gps.af0, -1.0);
        Ok(())
    }

    /// RINEX 3.05 GLONASS records are one line longer than in 3.04. Counting
    /// lines to skip them desynchronised the parser and dropped most of the GPS
    /// records that followed, leaving a day's file with only its first and last
    /// ephemerides.
    #[test]
    fn glonass_record_length_does_not_matter() -> Result<(), Box<dyn std::error::Error>> {
        let mut data = format!(
            "{:<60}RINEX VERSION / TYPE\n{:60}END OF HEADER\n",
            "     3.05           N: GNSS NAV DATA    M", ""
        );
        for hour in 0..3 {
            data.push_str(&format!("R01 2026 01 01 {hour:02} 00 00 0.0E+00\n"));
            data.push_str("    0\n    0\n    0\n    0\n");
            data.push_str(&format!("S120 2026 01 01 {hour:02} 00 00 0.0E+00\n"));
            data.push_str("    0\n    0\n    0\n");
            data.push_str(&format!(
                "G01 2026 01 01 {hour:02} 00 00{:19.12E}{:19.12E}{:19.12E}\n",
                0.0, 0.0, 0.0
            ));
            for _ in 0..7 {
                data.push_str(&format!(
                    "    {:19.12E}{:19.12E}{:19.12E}{:19.12E}\n",
                    0.0, 0.0, 0.0, 0.0
                ));
            }
        }
        let nav = parse(Box::new(Cursor::new(data)))?;
        assert_eq!(nav.gps.len(), 3);
        Ok(())
    }

    /// Galileo records keep raw health bits, take SISA / BGDs from the right
    /// fields, drop F/NAV-only records, and the header yields GAL iono, GST-UTC
    /// and GGTO.
    #[test]
    fn galileo_records_and_header_are_parsed() -> Result<(), Box<dyn std::error::Error>> {
        let mut data = format!(
            "{:<60}RINEX VERSION / TYPE\n",
            "     3.04           N: GNSS NAV DATA    M"
        );
        data.push_str(&format!(
            "{:<60}IONOSPHERIC CORR\n",
            format!("GAL  {:12.4E}{:12.4E}{:12.4E}", 63.0, -0.25, 0.0125)
        ));
        data.push_str(&format!(
            "{:<60}TIME SYSTEM CORR\n",
            format!(
                "GAUT {:17.10E}{:16.9E}{:7}{:5}",
                1.0e-9, 2.0e-15, 432_000, 2400
            )
        ));
        data.push_str(&format!(
            "{:<60}TIME SYSTEM CORR\n",
            format!(
                "GAGP {:17.10E}{:16.9E}{:7}{:5}",
                -3.5e-9, 1.0e-15, 345_600, 2401
            )
        ));
        data.push_str(&format!("{:60}END OF HEADER\n", ""));
        // (iode, data source): the second record is F/NAV only and is dropped.
        for (prn, iode, source) in [(1, 77.0, 517.0), (2, 78.0, 258.0)] {
            data.push_str(&format!(
                "E{prn:02} 2026 01 01 00 00 00{:19.12E}{:19.12E}{:19.12E}\n",
                1.0e-4, 0.0, 0.0
            ));
            let lines = [
                [iode, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 5440.6],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, 0.0, 0.0, 0.0],
                [0.0, source, 2400.0, 0.0],
                [3.12, 2.0, 4.0e-9, 5.0e-9],
                [0.0, 0.0, 0.0, 0.0],
            ];
            for l in lines {
                data.push_str(&format!(
                    "    {:19.12E}{:19.12E}{:19.12E}{:19.12E}\n",
                    l[0], l[1], l[2], l[3]
                ));
            }
        }
        let nav = parse(Box::new(Cursor::new(data)))?;
        let e = nav
            .galileo
            .first()
            .and_then(|set| set.first())
            .ok_or("missing E01")?;
        assert_eq!(e.svh, 2, "raw health bits, no +32");
        assert_eq!(e.sisa, 3.12);
        assert_eq!(e.bgda, 4.0e-9, "BGD(E1,E5a)");
        assert_eq!(e.tgd, 5.0e-9, "BGD(E1,E5b)");
        assert!(
            nav.galileo
                .iter()
                .all(|set| set.get(1).is_none_or(|s| !s.valid)),
            "F/NAV-only record must be skipped"
        );
        let u = nav.gal_utc;
        assert_eq!(u.ai, [63.0, -0.25, 0.0125]);
        assert_eq!((u.a0, u.a1, u.tot, u.wnt), (1.0e-9, 2.0e-15, 432_000, 2400));
        assert_eq!(
            (u.a0g, u.a1g, u.t0g, u.wn0g),
            (-3.5e-9, 1.0e-15, 345_600, 2401)
        );
        Ok(())
    }
}
