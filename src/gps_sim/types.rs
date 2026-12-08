//! Shared value types: GPS time, receiver location, ephemeris, ionospheric
//! corrections, and physical constants.
//!
//! All angle fields are in **radians** unless the name ends with `_deg`.
//! All times are in **seconds** unless stated otherwise.
//! All distances are in **metres**.

// ── Physical constants ────────────────────────────────────────────────────────

/// Physical and GPS signal constants referenced throughout the simulator.
pub mod consts {
    /// Speed of light in vacuum (m/s).
    pub const SPEED_OF_LIGHT: f64 = 299_792_458.0;

    /// GPS value of π (matches IS-GPS-200 exactly; slightly differs from
    /// `std::f64::consts::PI` but must be used for bit-accurate results).
    #[expect(
        clippy::approx_constant,
        reason = "IS-GPS-200 mandates this exact value; must not be replaced with std::f64::consts::PI"
    )]
    pub const GPS_PI: f64 = 3.141_592_653_589_8;

    /// Earth's rotation rate (rad/s), WGS-84.
    pub const OMEGA_EARTH: f64 = 7.292_115_146_7e-5;

    /// Earth's gravitational constant μ = GM (m³/s²), WGS-84.
    pub const GM_EARTH: f64 = 3.986_005e14;

    /// WGS-84 semi-major axis (m).
    pub const WGS84_A: f64 = 6_378_137.0;

    /// WGS-84 first eccentricity.
    pub const WGS84_E: f64 = 0.081_819_190_842_6;

    // ── L1 signal parameters ─────────────────────────────────────────────────

    /// GPS L1 carrier frequency (Hz).
    pub const FREQ_L1: f64 = 1_575_420_000.0;

    /// GPS L1 wavelength (m) = c / `f_L1`.
    pub const LAMBDA_L1: f64 = 0.190_293_672_798_365;

    /// C/A code chip rate (chips/s).
    pub const CODE_FREQ_CA: f64 = 1_023_000.0;

    /// Galileo E1 primary-code chip rate (chips/s).  E1 is BOC(1,1)-modulated, so
    /// the signal occupies roughly four times the chip rate in bandwidth.
    pub const CHIP_RATE_GALILEO: f64 = 1_023_000.0;

    /// Lowest IQ sample rate that carries the BOC(6,1) term of Galileo's
    /// CBOC(6,1,1/11) waveform (Hz); below it the term is dropped.
    pub const GAL_CBOC_MIN_FS: f64 = 14.322e6;

    /// Galileo E1 amplitude relative to GPS C/A at equal path loss.
    pub const GAL_E1_AMP: f64 = 0.8167;

    /// Reference range (m) Galileo path loss is normalised to
    /// (GPS uses 20 200 km).
    pub const GAL_REF_RANGE: f64 = 23_222_000.0;

    /// Carrier-to-code frequency ratio = `FREQ_L1` / `CODE_FREQ_CA` = 1540.
    ///
    /// # Correctness note
    /// Doppler code rate: `f_code = CODE_FREQ_CA + f_carr / CARR_TO_CODE`
    /// (divide by 1540, **not** multiply).
    pub const CARR_TO_CODE: f64 = 1_540.0;

    // ── Hardware sample-rate ceilings ────────────────────────────────────────

    /// Maximum IQ sample rate the `HackRF` One can accept (Hz).
    pub const HACKRF_MAX_SAMPLE_RATE: f64 = 20_000_000.0;

    /// Maximum IQ sample rate used for ADALM-PLUTO (Hz).
    ///
    /// The AD9363 itself goes higher, but USB throughput with 16-bit samples
    /// makes anything above this unreliable in practice.
    pub const PLUTO_MAX_SAMPLE_RATE: f64 = 20_000_000.0;

    // ── Simulation timing ────────────────────────────────────────────────────

    /// IQ sample rate fed to `HackRF` (Hz).
    pub const SAMPLE_RATE: f64 = 3_000_000.0;

    /// Duration of one IQ sample (s).
    pub const DT: f64 = 1.0 / SAMPLE_RATE;

    /// Duration of one GPS simulation step (s).
    /// Carrier/code frequencies and satellite positions are updated every step.
    pub const STEP_SECS: f64 = 0.1;

    /// Number of IQ samples generated per simulation step.
    /// = `STEP_SECS` / `DT` = 300 000.
    pub const SAMPLES_PER_STEP: usize = (STEP_SECS / DT) as usize;

    /// Maximum number of simultaneously tracked satellites.
    /// Increased to 24 to support multi-constellation (GPS + Galileo).
    pub const MAX_CHANNELS: usize = 24;

    /// Total number of GPS PRNs (1–32).
    pub const MAX_SATS: usize = 32;

    /// Maximum number of ephemeris sets loaded from a single RINEX file.
    /// One set ≈ one hour of data.  13 sets = ~13 hours.
    pub const MAX_EPH_SETS: usize = 13;

    /// `HackRF` USB bulk transfer buffer size (bytes).
    /// Each buffer holds 262 144 interleaved signed 8-bit I/Q samples.
    pub const HACKRF_BUF_BYTES: usize = 262_144;
}

// ── GNSS constellation ────────────────────────────────────────────────────────

/// Identifies which GNSS constellation a satellite belongs to.
///
/// Both supported constellations share the L1/E1 carrier at 1575.42 MHz,
/// so their IQ contributions can be combined in a single output buffer.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize, Default,
)]
pub enum Constellation {
    /// GPS L1 C/A (IS-GPS-200, WGS-84 reference frame).
    #[default]
    Gps,
    /// Galileo E1-B (Galileo OS SIS ICD, GTRF reference frame).
    Galileo,
}

impl Constellation {
    /// Earth gravitational constant μ = GM (m³/s²) for this constellation's reference frame.
    pub fn gm(self) -> f64 {
        match self {
            Self::Gps => 3.986_005e14,         // WGS-84
            Self::Galileo => 3.986_004_418e14, // GTRF ≈ CGCS2000
        }
    }

    /// Earth rotation rate (rad/s) for this constellation's reference frame.
    pub fn omega_e(self) -> f64 {
        match self {
            Self::Gps | Self::Galileo => 7.292_115_146_7e-5, // WGS-84 / GTRF
        }
    }

    /// Carrier frequency in Hz.
    ///
    /// Both supported signals share the 1575.42 MHz L1/E1 carrier so
    /// they can be combined into the same IQ output buffer.
    pub fn carrier_freq(self) -> f64 {
        1_575_420_000.0 // L1 / E1 = 1575.42 MHz
    }

    /// Maximum defined PRN number for this constellation.
    pub fn max_svs(self) -> u8 {
        match self {
            Self::Gps => 32,
            Self::Galileo => 36,
        }
    }

    /// Spreading-code chip rate (chips/s).
    pub fn chip_rate(self) -> f64 {
        match self {
            Self::Gps => consts::CODE_FREQ_CA,
            Self::Galileo => consts::CHIP_RATE_GALILEO,
        }
    }

    /// Minimum IQ sample rate that satisfies Nyquist for this signal's main lobe.
    ///
    /// Equals `2 × chip_rate` for the BPSK signal.  Galileo E1 is BOC(1,1): its
    /// main lobes sit ±1.023 MHz from the carrier and reach ±2.046 MHz, so it
    /// needs `4 × chip_rate`.  Sampling below this aliases the main lobe and
    /// degrades the correlation peak a receiver sees.  The BOC(6,1) term of the
    /// full CBOC waveform needs [`consts::GAL_CBOC_MIN_FS`] instead.
    pub fn nyquist_rate(self) -> f64 {
        match self {
            Self::Galileo => 4.0 * self.chip_rate(),
            Self::Gps => 2.0 * self.chip_rate(),
        }
    }

    /// IQ sample rate this signal is generated at when nothing constrains it.
    ///
    /// Galileo defaults to 15 MSPS, the lowest convenient rate that carries the
    /// BOC(6,1) term of CBOC(6,1,1/11) (its upper lobe edge is at ±7.16 MHz).
    pub fn preferred_sample_rate(self) -> f64 {
        match self {
            Self::Gps => consts::SAMPLE_RATE, // 3 MSPS — 2.93 samples/chip
            Self::Galileo => 15_000_000.0,    // 15 MSPS — full CBOC, 14.7 samples/chip
        }
    }
}

// ── GPS time ──────────────────────────────────────────────────────────────────

/// GPS time expressed as (week number, seconds-of-week).
///
/// The GPS epoch is 00:00:00 UTC on 6 January 1980.  The week number rolls
/// over every 1024 weeks (~19.7 years); we store it as `i32` so arithmetic
/// works correctly across rollovers.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GpsTime {
    /// GPS week number (may be modulo-1024 as broadcast; treat as unambiguous
    /// here — RINEX files contain the unambiguous week).
    pub week: i32,
    /// Seconds within the week \[0, 604 800).
    pub sec: f64,
}

impl GpsTime {
    /// Seconds in one GPS week.
    pub const SECS_PER_WEEK: f64 = 604_800.0;

    /// Return `self − other` in seconds, handling week-boundary crossing.
    #[inline]
    #[expect(
        clippy::should_implement_trait,
        reason = "returns f64, not Self; cannot implement Sub<GpsTime> for GpsTime here"
    )]
    pub fn sub(self, other: Self) -> f64 {
        (self.week - other.week) as f64 * Self::SECS_PER_WEEK + (self.sec - other.sec)
    }

    /// Return `self + dt` seconds, rolling the week forward/backward as needed.
    #[inline]
    pub fn add_secs(self, dt: f64) -> Self {
        let mut s = self.sec + dt;
        let mut w = self.week;
        if s >= Self::SECS_PER_WEEK {
            s -= Self::SECS_PER_WEEK;
            w += 1;
        } else if s < 0.0 {
            s += Self::SECS_PER_WEEK;
            w -= 1;
        }
        Self { week: w, sec: s }
    }
}

// ── UTC calendar date ─────────────────────────────────────────────────────────

/// Gregorian calendar date/time in UTC.
///
/// Used only for RINEX epoch parsing and display — all internal simulation
/// time uses [`GpsTime`].
#[derive(Debug, Clone, Copy, Default)]
pub struct UtcDate {
    pub year: i32,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub min: u8,
    pub sec: f64,
}

impl UtcDate {
    /// Convert UTC calendar date to GPS time.
    ///
    /// GPS epoch = 6 January 1980 00:00:00 UTC.
    /// Two-digit years ≥ 80 are interpreted as 19xx; < 80 as 20xx (RINEX 2
    /// convention).
    pub fn to_gps(self) -> GpsTime {
        // Cumulative days before each month (non-leap year).
        const DOY: [i32; 12] = [0, 31, 59, 90, 120, 151, 181, 212, 243, 273, 304, 334];

        let yr = if self.year < 100 {
            if self.year >= 80 {
                self.year + 1900
            } else {
                self.year + 2000
            }
        } else {
            self.year
        };

        let is_leap = (yr % 4 == 0 && yr % 100 != 0) || yr % 400 == 0;
        let leap_bonus = i32::from(is_leap && self.month > 2);
        let month_idx = (self.month.saturating_sub(1)) as usize;
        let day_of_year = DOY.get(month_idx).copied().unwrap_or(0) + self.day as i32 + leap_bonus;

        // Days from GPS epoch (6 Jan 1980 = day 6 of 1980) to 1 Jan of `yr`.
        let y0 = yr - 1980;
        let leap_days = (y0 + 3) / 4 - (y0 + 99) / 100 + (y0 + 399) / 400;
        // Subtract 6 because GPS epoch is Jan 6 (day 6 of year), not Jan 1.
        let days_since_gps_epoch = y0 * 365 + leap_days + day_of_year - 6;

        let week = days_since_gps_epoch / 7;
        let day_of_week = days_since_gps_epoch % 7;
        let sec = day_of_week as f64 * 86_400.0
            + self.hour as f64 * 3_600.0
            + self.min as f64 * 60.0
            + self.sec;

        GpsTime { week, sec }
    }
}

// ── Receiver location ─────────────────────────────────────────────────────────

/// Geodetic position of the simulated receiver.
///
/// Internally stored in radians/metres so coordinate functions receive the
/// values they expect directly without unit conversion at every call site.
#[derive(Debug, Clone, Copy)]
pub struct Location {
    /// Geodetic latitude (rad).
    pub lat_rad: f64,
    /// Geodetic longitude (rad).
    pub lon_rad: f64,
    /// Ellipsoidal height above WGS-84 (m).
    pub height_m: f64,
}

impl Location {
    /// Construct from decimal degrees and metres.
    pub fn degrees(lat: f64, lon: f64, height_m: f64) -> Self {
        Self {
            lat_rad: lat.to_radians(),
            lon_rad: lon.to_radians(),
            height_m,
        }
    }

    /// Construct from radians and metres.
    pub fn radians(lat_rad: f64, lon_rad: f64, height_m: f64) -> Self {
        Self {
            lat_rad,
            lon_rad,
            height_m,
        }
    }
}

// ── Simulation start time ─────────────────────────────────────────────────────

/// When the simulated signal begins.
#[derive(Debug, Clone, Copy)]
pub enum StartTime {
    /// Use current system clock converted to GPS time.
    Now,
    /// Explicit UTC date/time (converted to GPS time at build).
    DateTime(UtcDate),
    /// Explicit GPS week + seconds-of-week.
    Gps(GpsTime),
}

// ── Satellite ephemeris ───────────────────────────────────────────────────────

/// Broadcast satellite ephemeris decoded from a RINEX navigation file.
///
/// All orbit parameters follow IS-GPS-200 Table 20-III field definitions.
/// Angles are in radians (not semi-circles — the RINEX parser converts).
#[derive(Debug, Clone, Copy, Default)]
pub struct Ephemeris {
    /// `true` if this slot contains valid data parsed from RINEX.
    pub valid: bool,

    /// Which GNSS constellation this ephemeris belongs to.
    pub constellation: Constellation,

    /// SV health word. GPS: 0 = healthy, >31 = unhealthy per IS-GPS-200 §20.3.3.3
    /// (values in (0, 32) have 32 added during parsing to set the MSB). Galileo:
    /// the raw RINEX health bits (bit 0 E1-B DVS, bits 1–2 E1-B HS, bit 6 E5b DVS,
    /// bits 7–8 E5b HS), stored unmodified.
    pub svh: i32,

    /// Signal accuracy index (URA index).
    pub sva: i32,

    /// Issue of data, ephemeris.
    pub iode: i32,
    /// Issue of data, clock.
    pub iodc: i32,

    /// Clock reference time (GPS time).
    pub toc: GpsTime,
    /// Ephemeris reference time (GPS time).
    pub toe: GpsTime,

    // ── Clock correction ─────────────────────────────────────────────────────
    /// Group delay differential (s). For Galileo this is BGD(E1,E5b), the delay
    /// that applies to the I/NAV clock on single-frequency E1.
    pub tgd: f64,
    /// Galileo BGD(E1,E5a) broadcast group delay (s); unused by GPS.
    pub bgda: f64,
    /// Galileo signal-in-space accuracy (m); unused by GPS.
    pub sisa: f64,
    /// Clock bias at TOC (s).
    pub af0: f64,
    /// Clock drift (s/s).
    pub af1: f64,
    /// Clock drift rate (s/s²).
    pub af2: f64,

    // ── Keplerian elements ───────────────────────────────────────────────────
    /// Eccentricity (dimensionless).
    pub ecc: f64,
    /// Square root of semi-major axis (m^½).
    pub sqrta: f64,
    /// Mean anomaly at TOE (rad).
    pub m0: f64,
    /// Right ascension of ascending node at GPS week start (rad).
    pub omg0: f64,
    /// Inclination at TOE (rad).
    pub inc0: f64,
    /// Argument of perigee (rad).
    pub aop: f64,
    /// Rate of change of right ascension (rad/s).
    pub omgdot: f64,
    /// Rate of change of inclination (rad/s).
    pub idot: f64,
    /// Mean motion correction (rad/s).
    pub deltan: f64,

    // ── Second-harmonic orbit perturbation corrections ────────────────────────
    /// Cosine correction to argument of latitude (rad).
    pub cuc: f64,
    /// Sine correction to argument of latitude (rad).
    pub cus: f64,
    /// Cosine correction to inclination angle (rad).
    pub cic: f64,
    /// Sine correction to inclination angle (rad).
    pub cis: f64,
    /// Cosine correction to orbital radius (m).
    pub crc: f64,
    /// Sine correction to orbital radius (m).
    pub crs: f64,

    /// Curve-fit interval flag.
    pub fit: f64,
}

// ── Ionospheric / UTC parameters ──────────────────────────────────────────────

/// Klobuchar ionospheric model and UTC correction parameters.
///
/// These are broadcast on GPS subframe 4, page 18, and parsed from the RINEX
/// navigation file header.
#[derive(Debug, Clone, Copy, Default)]
pub struct IonoUtc {
    /// `true` when all three parameter groups (α, β, UTC) were found in the
    /// RINEX header.
    pub valid: bool,

    /// Klobuchar amplitude polynomial coefficients α₀–α₃.
    pub alpha: [f64; 4],
    /// Klobuchar period polynomial coefficients β₀–β₃.
    pub beta: [f64; 4],

    /// UTC correction polynomial constant term A₀ (s).
    pub a0: f64,
    /// UTC correction polynomial linear term A₁ (s/s).
    pub a1: f64,
    /// Current GPS–UTC leap-second offset (s).
    pub dtls: i32,
    /// UTC reference time (s of week).
    pub tot: i32,
    /// UTC reference week number.
    pub wnt: i32,
}

/// Galileo-specific header parameters of a RINEX 3 navigation file.
///
/// Holds the NeQuick-G ionosphere coefficients, GST–UTC conversion and the Galileo–GPS
/// time offset (GGTO). All zero when the file does not carry them.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct GalUtc {
    /// Effective ionisation level coefficients `ai0`, `ai1`, `ai2`.
    pub ai: [f64; 3],
    /// GST–UTC polynomial constant term (s).
    pub a0: f64,
    /// GST–UTC polynomial linear term (s/s).
    pub a1: f64,
    /// GST–UTC reference time (s of week).
    pub tot: i32,
    /// GST–UTC reference week (continuous count, same numbering as the GPS week).
    pub wnt: i32,
    /// GGTO constant term `A0G` (s).
    pub a0g: f64,
    /// GGTO rate term `A1G` (s/s).
    pub a1g: f64,
    /// GGTO reference time `t0G` (s of week).
    pub t0g: i32,
    /// GGTO reference week `WN0G` (continuous count).
    pub wn0g: i32,
}

impl GalUtc {
    /// Galileo–GPS time offset `GST − GPST` (s) at GPS time `g`:
    /// `A0G + A1G · (g − t0G)`.
    pub fn ggto(&self, g: GpsTime) -> f64 {
        self.a0g
            + self.a1g
                * ((g.sec - f64::from(self.t0g))
                    + f64::from(g.week - self.wn0g) * GpsTime::SECS_PER_WEEK)
    }
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    // ── Constellation constants ───────────────────────────────────────────────

    /// GPS uses the WGS-84 gravitational constant.
    #[test]
    fn gps_gm() {
        assert_eq!(Constellation::Gps.gm(), 3.986_005e14);
    }

    /// Galileo uses GTRF, whose GM differs from WGS-84.
    #[test]
    fn galileo_gm_differs_from_gps() {
        assert_ne!(Constellation::Galileo.gm(), Constellation::Gps.gm());
    }

    /// Galileo's Earth rotation rate matches WGS-84.
    #[test]
    fn omega_e_differs_by_constellation() {
        let gps_oe = Constellation::Gps.omega_e();
        let gal_oe = Constellation::Galileo.omega_e();
        assert_eq!(
            gal_oe, gps_oe,
            "Galileo omega_e should match GPS (WGS-84/GTRF)"
        );
    }

    /// Both constellations share the 1575.42 MHz carrier.
    #[test]
    fn shared_carrier_frequency() {
        assert_eq!(Constellation::Gps.carrier_freq(), 1_575_420_000.0);
        assert_eq!(Constellation::Galileo.carrier_freq(), 1_575_420_000.0);
    }

    /// `max_svs` returns ICD-correct constellation sizes.
    #[test]
    fn max_svs() {
        assert_eq!(Constellation::Gps.max_svs(), 32);
        assert_eq!(Constellation::Galileo.max_svs(), 36);
    }

    // ── GpsTime arithmetic ────────────────────────────────────────────────────

    /// `add_secs` rolls the week counter forward at week boundary.
    #[test]
    fn add_secs_rolls_week_forward() {
        let t = GpsTime {
            week: 100,
            sec: 604_799.9,
        };
        let t2 = t.add_secs(0.2);
        assert_eq!(t2.week, 101);
        assert!(
            (t2.sec - 0.1).abs() < 1e-9,
            "sec after rollover: {}",
            t2.sec
        );
    }

    /// `add_secs` rolls the week counter backward.
    #[test]
    fn add_secs_rolls_week_backward() {
        let t = GpsTime { week: 5, sec: 0.0 };
        let t2 = t.add_secs(-1.0);
        assert_eq!(t2.week, 4);
        assert!((t2.sec - (GpsTime::SECS_PER_WEEK - 1.0)).abs() < 1e-9);
    }

    /// sub returns signed difference in seconds across week boundary.
    #[test]
    fn sub_across_week() {
        let a = GpsTime { week: 2, sec: 0.0 };
        let b = GpsTime {
            week: 1,
            sec: 604_799.0,
        };
        let diff = a.sub(b);
        assert!((diff - 1.0).abs() < 1e-9, "diff = {diff}");
    }

    // ── UtcDate → GPS time conversion ─────────────────────────────────────────

    /// GPS epoch (6 Jan 1980 00:00:00 UTC) must convert to week=0, sec=0.
    #[test]
    fn gps_epoch_converts_to_zero() {
        let utc = UtcDate {
            year: 1980,
            month: 1,
            day: 6,
            hour: 0,
            min: 0,
            sec: 0.0,
        };
        let gps = utc.to_gps();
        assert_eq!(gps.week, 0, "GPS epoch should be week 0");
        assert!(gps.sec.abs() < 1e-9, "GPS epoch should be sec 0");
    }

    /// Two-digit year interpretation: ≥80 → 19xx, <80 → 20xx (RINEX 2 rule).
    #[test]
    fn two_digit_year_rinex2() {
        let y80 = UtcDate {
            year: 80,
            month: 1,
            day: 6,
            hour: 0,
            min: 0,
            sec: 0.0,
        };
        let y00 = UtcDate {
            year: 0,
            month: 1,
            day: 6,
            hour: 0,
            min: 0,
            sec: 0.0,
        };
        // year 80 → 1980, day 6 of Jan = GPS epoch → week 0
        assert_eq!(y80.to_gps().week, 0);
        // year 0 → 2000; 2000-01-06 is 20 years after GPS epoch ≈ week 1042
        assert!(
            y00.to_gps().week > 1000,
            "year 2000 Jan 6 should be well past week 1000"
        );
    }
}
