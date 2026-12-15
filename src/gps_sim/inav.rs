//! Galileo I/NAV (E1-B) navigation message encoder.
//!
//! An I/NAV *page* lasts 2 s and is two half-pages of 1 s each:
//!
//! ```text
//! even half:  E/O=0 | type=0 | data(k) 112 bits                         | tail 6
//! odd half:   E/O=1 | type=0 | data(j) 16 | OSNMA 40 | SAR 22 | spare 2
//!             | CRC-24Q 24 | SSP 8 | tail 6
//! ```
//!
//! Together `data(k)` and `data(j)` carry one 128-bit *word* (ICD Section 4.3).
//! Each 120-bit half is convolutionally encoded (rate 1/2, K = 7), block
//! interleaved 8 × 30, and prefixed with the 10-symbol sync pattern, giving 250
//! symbols per half and 500 per page at 250 sps — one symbol per 4 ms E1 code
//! period.
//!
//! This is a port of the C reference's `galWord` / `generateGalNavMsg`.  A
//! 30 s sub-frame follows the ICD page table ([`PAGE_WORD`]): ephemeris words
//! 1–4, ionosphere/BGD/health word 5, GST-UTC word 6, almanac words 7–10
//! (rotating through the constellation, 7/8 on odd sub-frames and 9/10 on even
//! ones, word 10 also carrying GGTO) and spare words 0 elsewhere.  Word types
//! 16–22 are replaced by spare words.
//!
//! The symbol buffer of one frame starts one second *before* the 30 s
//! sub-frame boundary `g0` (the last page of the previous sub-frame), so E1-B
//! pages start on odd seconds relative to `g0`, exactly as in the C reference.

use super::types::{Constellation, Ephemeris, GalUtc, GpsTime};
use std::f64::consts::{PI, TAU};
use std::sync::Arc;

/// Symbols in one 2-second page (even + odd half).
pub const SYMBOLS_PER_PAGE: usize = 500;

/// Pages held by one frame buffer: the page before `g0` plus the 15 pages of
/// the sub-frame.
pub const PAGES_PER_FRAME: usize = 16;

/// Symbols in one frame buffer (32 s).
pub const FRAME_SYMBOLS: usize = PAGES_PER_FRAME * SYMBOLS_PER_PAGE;

/// Sub-frame length in seconds.
pub const SUBFRAME_SECS: f64 = 30.0;

/// Offset between the GPS week count and the Galileo System Time week count
/// (GST epoch is 1999-08-22 = GPS week 1024).
pub const GST_WEEK_OFFSET: i32 = 1024;

/// Galileo satellites the almanac can describe.
pub const MAX_SAT: usize = 36;

/// Word type per page of the frame buffer; 7 stands for 7 or 9, 8 for 8 or 10.
const PAGE_WORD: [u8; PAGES_PER_FRAME] = [0, 2, 4, 6, 7, 8, 0, 0, 0, 0, 0, 1, 3, 5, 0, 0];

/// SSP byte by `(tow + 1) % 6 / 2` (SSP3, SSP1, SSP2).
const SSP: [u64; 3] = [0x2F, 0x04, 0x2B];

/// Bits in one even or odd half-page before FEC (114 payload + 6 tail).
const HALF_PAGE_BITS: usize = 120;

/// Symbols in one half-page after FEC (240) plus the 10-symbol sync pattern.
const HALF_PAGE_SYMBOLS: usize = 250;

/// I/NAV synchronisation pattern.
const SYNC: [u8; 10] = [0, 1, 0, 1, 1, 0, 0, 0, 0, 0];

/// Almanac data for one satellite, in the units the word encoders scale.
#[derive(Clone, Copy, Debug, Default)]
pub struct AlmanacEntry {
    /// SVID; `0` marks a satellite the almanac cannot represent.
    pub svid: u8,
    /// `√A − √A_nominal` (m^½).
    pub dsqrta: f64,
    /// Eccentricity.
    pub ecc: f64,
    /// Argument of perigee (rad).
    pub aop: f64,
    /// Inclination offset from the nominal 56° (rad).
    pub di: f64,
    /// Right ascension of the ascending node at the almanac epoch (rad).
    pub omg0: f64,
    /// Rate of right ascension (rad/s).
    pub omgdot: f64,
    /// Mean anomaly at the almanac epoch (rad).
    pub m0: f64,
    /// Clock bias at the almanac epoch (s).
    pub af0: f64,
    /// Clock drift (s/s).
    pub af1: f64,
    /// E1-B signal health (2 bits).
    pub hs: u8,
}

/// Constellation-wide data shared by every satellite's I/NAV message: the
/// almanac, GST-UTC / GGTO parameters and leap seconds.
#[derive(Clone, Debug)]
pub struct InavContext {
    alm: [AlmanacEntry; MAX_SAT],
    /// Almanac reference time of week (s), a multiple of 600.
    t0a: u32,
    /// Almanac reference week (GPS numbering).
    wna: i32,
    utc: GalUtc,
    /// Current GPS–UTC leap-second count broadcast in word 6.
    dtls: i32,
}

impl Default for InavContext {
    fn default() -> Self {
        Self {
            alm: [AlmanacEntry::default(); MAX_SAT],
            t0a: 0,
            wna: GST_WEEK_OFFSET,
            utc: GalUtc::default(),
            dtls: 0,
        }
    }
}

impl InavContext {
    /// Build the almanac from the ephemerides in use (`eph[prn - 1]`), with
    /// reference time `g` rounded down to 10 minutes.
    #[must_use]
    pub fn new(eph: &[Ephemeris], g: GpsTime, utc: GalUtc, dtls: i32) -> Self {
        let sqrta_nominal = 29_600_000.0_f64.sqrt();
        let inc_nominal = 56.0_f64.to_radians();
        let t0a = ((g.sec as i64) / 600 * 600) as u32;
        let mut alm = [AlmanacEntry::default(); MAX_SAT];

        for (index, (slot, e)) in alm.iter_mut().zip(eph).enumerate() {
            if !e.valid {
                continue;
            }
            let dsqrta = e.sqrta - sqrta_nominal;
            // Skip satellites the almanac cannot represent (eccentric orbits).
            if dsqrta.abs() >= 8.0 || e.ecc >= 0.03 {
                continue;
            }
            let dt = f64::from(t0a) - e.toe.sec
                + f64::from(g.week - e.toe.week) * GpsTime::SECS_PER_WEEK;
            let n = (Constellation::Galileo.gm() / (e.sqrta.powi(2)).powi(3)).sqrt() + e.deltan;
            let dt_clk = f64::from(t0a) - e.toc.sec
                + f64::from(g.week - e.toc.week) * GpsTime::SECS_PER_WEEK;
            *slot = AlmanacEntry {
                svid: (index + 1) as u8,
                dsqrta,
                ecc: e.ecc,
                aop: e.aop,
                di: e.inc0 + e.idot * dt - inc_nominal,
                omg0: wrap_pi(e.omg0 + e.omgdot * dt),
                omgdot: e.omgdot,
                m0: wrap_pi(e.m0 + n * dt),
                af0: e.af0 + e.af1 * dt_clk,
                af1: e.af1,
                hs: ((e.svh >> 1) & 0x3) as u8,
            };
        }
        Self {
            alm,
            t0a,
            wna: g.week,
            utc,
            dtls,
        }
    }

    fn almanac(&self, index: usize) -> AlmanacEntry {
        self.alm.get(index % MAX_SAT).copied().unwrap_or_default()
    }
}

fn wrap_pi(x: f64) -> f64 {
    x - TAU * (x / TAU).round()
}

/// Everything needed to build any I/NAV page for one satellite.
#[derive(Clone, Debug)]
pub struct InavMessage {
    eph: Ephemeris,
    prn: u8,
    ctx: Arc<InavContext>,
}

impl InavMessage {
    /// Encoder for Galileo satellite `prn` broadcasting `eph`.
    #[must_use]
    pub fn new(eph: &Ephemeris, prn: u8, ctx: Arc<InavContext>) -> Self {
        Self {
            eph: *eph,
            prn,
            ctx,
        }
    }

    /// Build the 128-bit word of type `wt` carried by the page starting at GST
    /// `gp`; `alm` is the index of the first of the three almanacs used by word
    /// types 7–10.
    #[must_use]
    #[expect(
        clippy::too_many_lines,
        reason = "one arm per I/NAV word type, mirroring galWord"
    )]
    pub fn word(&self, wt: u8, gp: GpsTime, alm: usize) -> u128 {
        let eph = &self.eph;
        let ctx = &*self.ctx;
        let wn = i64::from(gp.week - GST_WEEK_OFFSET);
        let tow = (gp.sec + 0.5) as i64;
        let iodnav = i64::from(eph.iode) & 0x3FF;
        let iod_a = i64::from(ctx.t0a / 600) & 0xF;
        let wna = i64::from(ctx.wna - GST_WEEK_OFFSET) & 0x3;
        let hs = i64::from((eph.svh >> 1) & 0x3);
        let dvs = i64::from(eph.svh & 0x1);
        let (a1, a2, a3) = (ctx.almanac(alm), ctx.almanac(alm + 1), ctx.almanac(alm + 2));
        let t0a_units = i64::from(ctx.t0a / 600);

        let mut w = BitWriter::default();
        w.push(i64::from(wt), 6);
        match wt {
            1 => {
                w.push(iodnav, 10);
                w.push((eph.toe.sec / 60.0 + 0.5) as i64, 14);
                w.push(gs(eph.m0 / PI, 31), 32);
                w.push(gs(eph.ecc, 33), 32);
                w.push(gs(eph.sqrta, 19), 32);
            }
            2 => {
                w.push(iodnav, 10);
                w.push(gs(eph.omg0 / PI, 31), 32);
                w.push(gs(eph.inc0 / PI, 31), 32);
                w.push(gs(eph.aop / PI, 31), 32);
                w.push(gs(eph.idot / PI, 43), 14);
            }
            3 => {
                w.push(iodnav, 10);
                w.push(gs(eph.omgdot / PI, 43), 24);
                w.push(gs(eph.deltan / PI, 43), 16);
                w.push(gs(eph.cuc, 29), 16);
                w.push(gs(eph.cus, 29), 16);
                w.push(gs(eph.crc, 5), 16);
                w.push(gs(eph.crs, 5), 16);
                w.push(sisa_index(eph.sisa), 8);
            }
            4 => {
                w.push(iodnav, 10);
                w.push(i64::from(self.prn), 6);
                w.push(gs(eph.cic, 29), 16);
                w.push(gs(eph.cis, 29), 16);
                w.push((eph.toc.sec / 60.0 + 0.5) as i64, 14);
                w.push(gs(eph.af0, 34), 31);
                w.push(gs(eph.af1, 46), 21);
                w.push(gs(eph.af2, 59), 6);
            }
            5 => {
                w.push(gs(ctx.utc.ai[0], 2), 11);
                w.push(gs(ctx.utc.ai[1], 8), 11);
                w.push(gs(ctx.utc.ai[2], 15), 14);
                w.push(0, 5); // ionospheric disturbance flags
                w.push(gs(eph.bgda, 32), 10);
                w.push(gs(eph.tgd, 32), 10);
                w.push(i64::from((eph.svh >> 7) & 0x3), 2); // E5b HS
                w.push(hs, 2); // E1-B HS
                w.push(i64::from((eph.svh >> 6) & 0x1), 1); // E5b DVS
                w.push(dvs, 1); // E1-B DVS
                w.push(wn, 12);
                w.push(tow, 20);
            }
            6 => {
                // Same defaults as the GPS LNAV message: no leap second scheduled.
                let (wnlsf, dn, dtlsf) = (1929 - i64::from(GST_WEEK_OFFSET), 7, 18);
                w.push(gs(ctx.utc.a0, 30), 32);
                w.push(gs(ctx.utc.a1, 50), 24);
                w.push(i64::from(ctx.dtls), 8);
                w.push(i64::from(ctx.utc.tot / 3600), 8);
                w.push(i64::from(ctx.utc.wnt - GST_WEEK_OFFSET), 8);
                w.push(wnlsf, 8);
                w.push(dn, 3);
                w.push(dtlsf, 8);
                w.push(tow, 20);
            }
            7 => {
                w.push(iod_a, 4);
                w.push(wna, 2);
                w.push(t0a_units, 10);
                push_alm_orbit(&mut w, &a1);
                w.push(gs(a1.m0 / PI, 15), 16);
            }
            8 => {
                w.push(iod_a, 4);
                push_alm_clock(&mut w, &a1);
                push_alm_orbit(&mut w, &a2);
            }
            9 => {
                w.push(iod_a, 4);
                w.push(wna, 2);
                w.push(t0a_units, 10);
                w.push(gs(a2.m0 / PI, 15), 16);
                push_alm_clock(&mut w, &a2);
                w.push(i64::from(a3.svid), 6);
                w.push(gs(a3.dsqrta, 9), 13);
                w.push(gs(a3.ecc, 16), 11);
                w.push(gs(a3.aop / PI, 15), 16);
                w.push(gs(a3.di / PI, 14), 11);
            }
            10 => {
                w.push(iod_a, 4);
                w.push(gs(a3.omg0 / PI, 15), 16);
                w.push(gs(a3.omgdot / PI, 33), 11);
                w.push(gs(a3.m0 / PI, 15), 16);
                push_alm_clock(&mut w, &a3);
                w.push(gs(ctx.utc.a0g, 35), 16);
                w.push(gs(ctx.utc.a1g, 51), 12);
                w.push(i64::from(ctx.utc.t0g / 3600), 8);
                w.push(i64::from(ctx.utc.wn0g - GST_WEEK_OFFSET), 6);
            }
            _ => {
                w.push(2, 2); // time field 0b10: WN and TOW are valid
                w.push(0, 88);
                w.push(wn, 12);
                w.push(tow, 20);
            }
        }
        w.word
    }

    /// The [`FRAME_SYMBOLS`] bipolar data symbols (`+1` for bit 0, `-1` for
    /// bit 1) of the frame whose 30 s sub-frame boundary is `g0`.
    ///
    /// The buffer starts at `g0 − 1 s`.  `g0` must be a multiple of 30 s.
    #[must_use]
    pub fn frame_symbols(&self, g0: GpsTime) -> Vec<i8> {
        // Sub-frame ID within the 720 s frame, and the almanacs it carries.
        let sfid = ((g0.sec as u64) % 720) / 30 + 1;
        let alm = (18 + 3 * ((sfid - 1) / 2) as usize) % MAX_SAT;

        let mut out = Vec::with_capacity(FRAME_SYMBOLS);
        for (k, &base) in PAGE_WORD.iter().enumerate() {
            let gp = g0.add_secs(-1.0 + 2.0 * k as f64);
            let tow = (gp.sec + 0.5) as u64;
            let wt = if matches!(base, 7 | 8) && sfid.is_multiple_of(2) {
                base + 2
            } else {
                base
            };
            let (even, odd) = half_pages(self.word(wt, gp, alm), tow);
            for half in [&even, &odd] {
                out.extend(
                    encode_half_page(half)
                        .iter()
                        .map(|&b| if b == 0 { 1i8 } else { -1i8 }),
                );
            }
        }
        out
    }
}

/// Sequential MSB-first bit writer for a 128-bit word.
#[derive(Default)]
struct BitWriter {
    word: u128,
    pos: u32,
}

impl BitWriter {
    /// Append the low `len` bits of `value` (two's complement for negatives).
    fn push(&mut self, value: i64, len: u32) {
        self.pos += len;
        let mask = (1u128 << len) - 1;
        self.word |= (value as u128 & mask) << (128 - self.pos);
    }
}

/// Scale `x` by `2^n` and round to the nearest integer.
fn gs(x: f64, n: i32) -> i64 {
    (x * 2f64.powi(n)).round() as i64
}

/// SISA index (ICD Table 80) for a SISA in metres.
fn sisa_index(sisa: f64) -> i64 {
    if sisa < 0.0 {
        255
    } else if sisa < 0.5 {
        (sisa / 0.01).round() as i64
    } else if sisa < 1.0 {
        50 + ((sisa - 0.5) / 0.02).round() as i64
    } else if sisa < 2.0 {
        75 + ((sisa - 1.0) / 0.04).round() as i64
    } else if sisa <= 6.0 {
        100 + ((sisa - 2.0) / 0.16).round() as i64
    } else {
        255
    }
}

/// Orbital part of an almanac entry: SVID through Ω̇.
fn push_alm_orbit(w: &mut BitWriter, a: &AlmanacEntry) {
    w.push(i64::from(a.svid), 6);
    w.push(gs(a.dsqrta, 9), 13);
    w.push(gs(a.ecc, 16), 11);
    w.push(gs(a.aop / PI, 15), 16);
    w.push(gs(a.di / PI, 14), 11);
    w.push(gs(a.omg0 / PI, 15), 16);
    w.push(gs(a.omgdot / PI, 33), 11);
}

/// Clock and health part of an almanac entry.
fn push_alm_clock(w: &mut BitWriter, a: &AlmanacEntry) {
    w.push(gs(a.af0, 19), 16);
    w.push(gs(a.af1, 38), 13);
    w.push(i64::from(a.hs), 2); // E5b HS
    w.push(i64::from(a.hs), 2); // E1-B HS
}

/// Split a word into the 120-bit even and odd half-pages (before FEC).
///
/// `tow` is the start of the page; it selects the SSP byte.
fn half_pages(word: u128, tow: u64) -> ([u8; HALF_PAGE_BITS], [u8; HALF_PAGE_BITS]) {
    let bit = |n: u32| ((word >> (128 - n)) & 1) as u8;
    let mut even = [0u8; HALF_PAGE_BITS];
    let mut odd = [0u8; HALF_PAGE_BITS];

    // even: E/O = 0, page type = 0, then data(k) = word bits 1..=112; the
    // 6-bit tail stays zero.
    for (n, slot) in (1..=112u32).zip(even.iter_mut().skip(2)) {
        *slot = bit(n);
    }

    // odd: E/O = 1, page type = 0, data(j) = word bits 113..=128, then OSNMA
    // (zero), SAR (spare start bit 1), spare, CRC and SSP.
    if let Some(slot) = odd.first_mut() {
        *slot = 1;
    }
    for (n, slot) in (113..=128u32).zip(odd.iter_mut().skip(2)) {
        *slot = bit(n);
    }
    if let Some(slot) = odd.get_mut(58) {
        *slot = 1;
    }

    // CRC-24Q covers even[0..114] followed by odd[0..82].
    let crc = crc24q(even.iter().take(114).chain(odd.iter().take(82)).copied());
    for (i, slot) in odd.iter_mut().skip(82).take(24).enumerate() {
        *slot = ((crc >> (23 - i)) & 1) as u8;
    }
    let ssp = SSP
        .get((((tow + 1) % 6) / 2) as usize)
        .copied()
        .unwrap_or(0);
    for (i, slot) in odd.iter_mut().skip(106).take(8).enumerate() {
        *slot = ((ssp >> (7 - i)) & 1) as u8;
    }
    (even, odd)
}

/// Bitwise CRC-24Q (polynomial `0x1864CFB`, zero initial value, MSB first).
fn crc24q(bits: impl Iterator<Item = u8>) -> u32 {
    let mut crc = 0u32;
    for b in bits {
        let feedback = ((crc >> 23) & 1) as u8 ^ b;
        crc = (crc << 1) & 0xFF_FFFF;
        if feedback == 1 {
            crc ^= 0x86_4CFB;
        }
    }
    crc
}

/// Tap masks of the rate-1/2 convolutional encoder, newest bit at bit 0.
/// G1 = 171 octal, G2 = 133 octal.
const G1_TAPS: u32 = 0b100_1111;
const G2_TAPS: u32 = 0b110_1101;

/// FEC-encode one 120-bit half-page, interleave it, and prefix the sync word.
fn encode_half_page(bits: &[u8; HALF_PAGE_BITS]) -> [u8; HALF_PAGE_SYMBOLS] {
    // Convolutional encoding: output G1, then the *inverted* G2.
    let mut coded = [0u8; 2 * HALF_PAGE_BITS];
    let mut reg = 0u32;
    for (&u, pair) in bits.iter().zip(coded.chunks_exact_mut(2)) {
        reg = ((reg << 1) | u32::from(u)) & 0x7F;
        let g1 = (reg & G1_TAPS).count_ones() & 1;
        let g2 = (reg & G2_TAPS).count_ones() & 1;
        for (slot, value) in pair.iter_mut().zip([g1, 1 - g2]) {
            *slot = value as u8;
        }
    }

    // Block interleaver: 30 columns written, 8 rows read.
    let mut out = [0u8; HALF_PAGE_SYMBOLS];
    for (i, slot) in out.iter_mut().skip(SYNC.len()).enumerate() {
        let (row, col) = (i / 30, i % 30);
        *slot = coded.get(col * 8 + row).copied().unwrap_or(0);
    }
    for (slot, &s) in out.iter_mut().zip(SYNC.iter()) {
        *slot = s;
    }
    out
}

#[expect(
    clippy::indexing_slicing,
    reason = "test code indexes fixed-size bit arrays with loop-bounded indices"
)]
#[cfg(test)]
mod tests {
    use super::*;

    const WEEK: i32 = 1024 + 1340;
    /// A 30 s sub-frame boundary whose 720 s frame index (`sfid`) is odd and
    /// the next one even.
    const G0_ODD: f64 = 100_080.0; // 100_080 % 720 = 0  → sfid 1
    const G0_EVEN: f64 = 100_110.0; // sfid 2

    fn sample_eph(prn_offset: f64) -> Ephemeris {
        Ephemeris {
            valid: true,
            constellation: Constellation::Galileo,
            iode: 0x2A5,
            toe: GpsTime {
                week: WEEK,
                sec: 345_600.0,
            },
            toc: GpsTime {
                week: WEEK,
                sec: 345_600.0,
            },
            m0: 1.234_567 + prn_offset,
            ecc: 0.000_345,
            sqrta: 5_440.588_2,
            omg0: -2.345_678,
            inc0: 0.977_384,
            aop: 0.654_321,
            omgdot: -5.5e-9,
            idot: 1.1e-10,
            deltan: 3.1e-9,
            cuc: -2.1e-6,
            cus: 5.6e-6,
            cic: 1.2e-7,
            cis: -9.1e-8,
            crc: 215.5,
            crs: -12.75,
            af0: -1.234e-4,
            af1: -3.5e-12,
            af2: 0.0,
            tgd: -2.1e-9,
            bgda: 3.2e-9,
            sisa: 3.12,
            svh: 0b1_0100_0010 | 1, // E5b HS=2, E1-B HS=1, E1-B DVS=1
            ..Default::default()
        }
    }

    fn utc() -> GalUtc {
        GalUtc {
            ai: [63.0, -0.25, 0.0125],
            a0: 1.0e-9,
            a1: 2.0e-15,
            tot: 432_000,
            wnt: 2400,
            a0g: -3.5e-9,
            a1g: 1.0e-15,
            t0g: 345_600,
            wn0g: 2401,
        }
    }

    /// Almanac with every satellite present, each with a distinct mean anomaly.
    fn context() -> Arc<InavContext> {
        let eph: Vec<Ephemeris> = (0..MAX_SAT).map(|i| sample_eph(i as f64 * 0.01)).collect();
        let g = GpsTime {
            week: WEEK,
            sec: 345_700.0,
        };
        Arc::new(InavContext::new(&eph, g, utc(), 18))
    }

    fn message() -> InavMessage {
        InavMessage::new(&sample_eph(0.0), 11, context())
    }

    fn at(sec: f64) -> GpsTime {
        GpsTime { week: WEEK, sec }
    }

    /// Read `len` bits starting at ICD data bit `first` (1-based, MSB first).
    fn field(word: u128, first: u32, len: u32) -> u128 {
        (word >> (128 - (first - 1) - len)) & ((1u128 << len) - 1)
    }

    fn signed(word: u128, first: u32, len: u32) -> i64 {
        let raw = field(word, first, len) as i64;
        if raw >> (len - 1) == 1 {
            raw - (1i64 << len)
        } else {
            raw
        }
    }

    fn real(word: u128, first: u32, len: u32, exp: i32) -> f64 {
        signed(word, first, len) as f64 * 2f64.powi(exp)
    }

    /// CRC-24Q check value from the standard catalogue.
    #[test]
    fn crc24q_check_value() {
        let bits = b"123456789"
            .iter()
            .flat_map(|byte| (0..8).rev().map(move |i| (byte >> i) & 1));
        assert_eq!(crc24q(bits), 0x00CD_E703, "CRC-24Q of \"123456789\"");
    }

    /// Fields are decoded by ICD data-bit number, not by the encoder's own
    /// constants, so a misplaced field shows up as a wrong value.
    #[test]
    fn ephemeris_words_round_trip() {
        let eph = sample_eph(0.0);
        let msg = message();
        let gp = at(100_001.0);
        let [w1, w2, w3, w4] = [1, 2, 3, 4].map(|t| msg.word(t, gp, 0));

        for (w, wt) in [(w1, 1), (w2, 2), (w3, 3), (w4, 4)] {
            assert_eq!(field(w, 1, 6), wt, "word type");
            assert_eq!(field(w, 7, 10), 0x2A5, "IODnav in word {wt}");
        }
        assert_eq!(field(w1, 17, 14), 5_760, "t0e in 60 s units");
        assert!((real(w1, 31, 32, -31) * PI - eph.m0).abs() < 1e-8, "M0");
        assert!((field(w1, 63, 32) as f64 * 2f64.powi(-33) - eph.ecc).abs() < 1e-9);
        assert!((field(w1, 95, 32) as f64 * 2f64.powi(-19) - eph.sqrta).abs() < 1e-5);

        assert!(
            (real(w2, 17, 32, -31) * PI - eph.omg0).abs() < 1e-8,
            "Omega0"
        );
        assert!((real(w2, 49, 32, -31) * PI - eph.inc0).abs() < 1e-8, "i0");
        assert!((real(w2, 81, 32, -31) * PI - eph.aop).abs() < 1e-8, "omega");
        assert!(
            (real(w2, 113, 14, -43) * PI - eph.idot).abs() < 1e-12,
            "idot"
        );

        assert!(
            (real(w3, 17, 24, -43) * PI - eph.omgdot).abs() < 4e-13,
            "Omega dot"
        );
        assert!(
            (real(w3, 41, 16, -43) * PI - eph.deltan).abs() < 4e-13,
            "delta n"
        );
        assert!((real(w3, 89, 16, -5) - eph.crc).abs() < 0.04, "Crc");
        assert!((real(w3, 105, 16, -5) - eph.crs).abs() < 0.04, "Crs");
        assert_eq!(field(w3, 121, 8), 107, "SISA index of 3.12 m");

        assert_eq!(field(w4, 17, 6), 11, "SVID");
        assert!((real(w4, 23, 16, -29) - eph.cic).abs() < 2e-9, "Cic");
        assert_eq!(field(w4, 55, 14), 5_760, "t0c in 60 s units");
        assert!((real(w4, 69, 31, -34) - eph.af0).abs() < 1e-10, "af0");
        assert!((real(w4, 100, 21, -46) - eph.af1).abs() < 1e-13, "af1");
    }

    #[test]
    fn sisa_index_follows_the_icd_ranges() {
        assert_eq!(sisa_index(0.31), 31);
        assert_eq!(sisa_index(0.76), 63);
        assert_eq!(sisa_index(1.2), 80);
        assert_eq!(sisa_index(3.12), 107);
        assert_eq!(sisa_index(-1.0), 255);
        assert_eq!(sisa_index(7.0), 255);
    }

    /// Word 5: ionosphere, both BGDs, health/validity flags, GST.
    #[test]
    fn word_5_carries_iono_bgd_health_and_gst() {
        let w = message().word(5, at(100_025.0), 0);
        assert_eq!(field(w, 1, 6), 5);
        assert!((real(w, 7, 11, -2) - 63.0).abs() < 0.25, "ai0");
        assert!((real(w, 18, 11, -8) + 0.25).abs() < 1.0 / 256.0, "ai1");
        assert!(
            (real(w, 29, 14, -15) - 0.0125).abs() < 1.0 / 32_768.0,
            "ai2"
        );
        assert_eq!(field(w, 43, 5), 0, "disturbance flags");
        assert!((real(w, 48, 10, -32) - 3.2e-9).abs() < 3e-10, "BGD E1-E5a");
        assert!((real(w, 58, 10, -32) + 2.1e-9).abs() < 3e-10, "BGD E1-E5b");
        assert_eq!(field(w, 68, 2), 2, "E5b HS");
        assert_eq!(field(w, 70, 2), 1, "E1-B HS");
        assert_eq!(field(w, 72, 1), 1, "E5b DVS");
        assert_eq!(field(w, 73, 1), 1, "E1-B DVS");
        assert_eq!(field(w, 74, 12), 1340, "WN");
        assert_eq!(field(w, 86, 20), 100_025, "TOW");
    }

    /// Word 6: GST-UTC conversion.
    #[test]
    fn word_6_carries_gst_utc() {
        let w = message().word(6, at(100_005.0), 0);
        assert_eq!(field(w, 1, 6), 6);
        assert!((real(w, 7, 32, -30) - 1.0e-9).abs() < 1e-9, "A0");
        assert!((real(w, 39, 24, -50) - 2.0e-15).abs() < 1e-15, "A1");
        assert_eq!(field(w, 63, 8), 18, "leap seconds");
        assert_eq!(field(w, 71, 8), 120, "t0t in hours");
        assert_eq!(field(w, 79, 8), (2400u128 - 1024) & 0xFF, "WN0t");
        assert_eq!(field(w, 87, 8), (1929 - 1024) & 0xFF, "WNLSF");
        assert_eq!(field(w, 95, 3), 7, "DN");
        assert_eq!(field(w, 98, 8), 18, "dtLSF");
        assert_eq!(field(w, 106, 20), 100_005, "TOW");
    }

    /// Words 7–10: almanac rotation and GGTO, by ICD bit number. The almanac
    /// starts at index 3, so words 7, 8 and 9/10 describe PRN 4, 5 and 6.
    #[test]
    fn almanac_words_and_ggto_round_trip() {
        let msg = message();
        let gp = at(100_009.0);
        let (w7, w8, w9, w10) = (
            msg.word(7, gp, 3),
            msg.word(8, gp, 3),
            msg.word(9, gp, 3),
            msg.word(10, gp, 3),
        );
        let iod_a = (345_600 / 600) & 0xF;
        for w in [w7, w8, w9, w10] {
            assert_eq!(field(w, 7, 4), iod_a, "IODa");
        }
        assert_eq!(
            field(w7, 11, 2),
            u128::from((WEEK - 1024) as u32 & 3),
            "WNa"
        );
        assert_eq!(field(w7, 13, 10), 576, "t0a in 600 s units");
        assert_eq!(field(w7, 23, 6), 4, "SVID1");
        let dsqrta = real(w7, 29, 13, -9);
        assert!((dsqrta - (5_440.588_2 - 29_600_000.0_f64.sqrt())).abs() < 1e-2);
        assert!((field(w7, 42, 11) as f64 * 2f64.powi(-16) - 0.000_345).abs() < 1e-4);
        assert!(
            (real(w7, 53, 16, -15) * PI - 0.654_321).abs() < 1e-3,
            "omega"
        );
        assert_eq!(field(w8, 44, 6), 5, "SVID2");
        assert_eq!(field(w9, 72, 6), 6, "SVID3");
        assert_eq!(
            field(w8, 40, 2),
            field(w8, 42, 2),
            "E5bHS = E1BHS in almanac"
        );

        // GGTO in word 10.
        assert!((real(w10, 87, 16, -35) + 3.5e-9).abs() < 1e-10, "A0G");
        assert!((real(w10, 103, 12, -51) - 1.0e-15).abs() < 1e-15, "A1G");
        assert_eq!(field(w10, 115, 8), 96, "t0G in hours");
        assert_eq!(field(w10, 123, 6), (2401 - 1024) & 0x3F, "WN0G");
    }

    /// Word 0 (spare) carries a valid-time flag, WN and TOW.
    #[test]
    fn spare_word_carries_gst() {
        let w = message().word(0, at(100_011.0), 0);
        assert_eq!(field(w, 1, 6), 0);
        assert_eq!(field(w, 7, 2), 2, "time-valid flag");
        assert_eq!(field(w, 97, 12), 1340, "WN");
        assert_eq!(field(w, 109, 20), 100_011, "TOW");
    }

    /// CRC remainder property: running the CRC over the protected bits followed
    /// by the transmitted CRC must leave a zero remainder.
    #[test]
    fn page_crc_has_zero_remainder() {
        let (even, odd) = half_pages(message().word(1, at(100_003.0), 0), 100_003);
        assert_eq!(even[0], 0, "even/odd flag of even half");
        assert_eq!(odd[0], 1, "even/odd flag of odd half");
        assert_eq!(odd[58], 1, "SAR spare start bit");
        let covered = even[..114]
            .iter()
            .chain(&odd[..82])
            .chain(&odd[82..106])
            .copied();
        assert_eq!(crc24q(covered), 0, "CRC remainder");
        assert!(even[114..].iter().all(|&b| b == 0), "even tail");
        assert!(odd[114..].iter().all(|&b| b == 0), "odd tail");
    }

    /// The SSP byte cycles 0x2F, 0x04, 0x2B with the page's start time.
    #[test]
    fn ssp_follows_the_page_time() {
        for (tow, expected) in [(5u64, 0x2Fu64), (7, 0x04), (9, 0x2B), (11, 0x2F)] {
            let (_, odd) = half_pages(0, tow);
            let ssp = odd[106..114]
                .iter()
                .fold(0u64, |a, &b| (a << 1) | u64::from(b));
            assert_eq!(ssp, expected, "tow {tow}");
        }
    }

    /// Impulse response of the encoder: G1 = 171, G2 = 133 (inverted).
    #[test]
    fn fec_impulse_response() {
        let mut bits = [0u8; HALF_PAGE_BITS];
        bits[0] = 1;
        let mut reg_out = [0u8; 2 * HALF_PAGE_BITS];
        let mut reg = 0u32;
        for (t, &u) in bits.iter().enumerate() {
            reg = ((reg << 1) | u32::from(u)) & 0x7F;
            reg_out[2 * t] = ((reg & G1_TAPS).count_ones() & 1) as u8;
            reg_out[2 * t + 1] = 1 - ((reg & G2_TAPS).count_ones() & 1) as u8;
        }
        let g1: Vec<u8> = reg_out.iter().step_by(2).take(7).copied().collect();
        let g2: Vec<u8> = reg_out.iter().skip(1).step_by(2).take(7).copied().collect();
        assert_eq!(g1, [1, 1, 1, 1, 0, 0, 1], "G1 = 171 octal");
        assert_eq!(g2, [0, 1, 0, 0, 1, 0, 0], "G2 = 133 octal, inverted");
    }

    /// Undo sync, interleaving and FEC the way a receiver does.
    fn decode_part(symbols: &[i8]) -> [u8; HALF_PAGE_BITS] {
        let tx: Vec<u8> = symbols.iter().map(|&s| u8::from(s < 0)).collect();
        assert_eq!(&tx[..10], &SYNC, "sync pattern");
        let mut coded = [0u8; 240];
        for i in 0..240 {
            coded[(i % 30) * 8 + i / 30] = tx[10 + i];
        }
        let mut reg = 0u32;
        let mut decoded = [0u8; HALF_PAGE_BITS];
        for t in 0..HALF_PAGE_BITS {
            let past = (reg << 1) & 0x7F & G1_TAPS;
            let u = coded[2 * t] ^ (past.count_ones() & 1) as u8;
            decoded[t] = u;
            reg = ((reg << 1) | u32::from(u)) & 0x7F;
            let g2 = 1 - ((reg & G2_TAPS).count_ones() & 1) as u8;
            assert_eq!(coded[2 * t + 1], g2, "G2 branch at bit {t}");
        }
        decoded
    }

    /// Rebuild the 128-bit word of page `k` from the transmitted symbols.
    fn page_word(symbols: &[i8], k: usize) -> u128 {
        let even = decode_part(&symbols[k * 500..k * 500 + 250]);
        let odd = decode_part(&symbols[k * 500 + 250..(k + 1) * 500]);
        let mut word = 0u128;
        for &b in even[2..114].iter().chain(&odd[2..18]) {
            word = (word << 1) | u128::from(b);
        }
        word
    }

    /// The frame follows the ICD page table, starts one second before `g0`,
    /// and every page carries the TOW of its own start.
    #[test]
    fn frame_follows_the_page_table() {
        let msg = message();
        for (g0, w_a, w_b) in [(G0_ODD, 7, 8), (G0_EVEN, 9, 10)] {
            let symbols = msg.frame_symbols(at(g0));
            assert_eq!(symbols.len(), FRAME_SYMBOLS);
            assert!(symbols.iter().all(|&s| s == 1 || s == -1));
            let types: Vec<u128> = (0..PAGES_PER_FRAME)
                .map(|k| field(page_word(&symbols, k), 1, 6))
                .collect();
            let expected = [0, 2, 4, 6, w_a, w_b, 0, 0, 0, 0, 0, 1, 3, 5, 0, 0];
            assert_eq!(types, expected, "word types, g0 {g0}");

            // Page 13 carries word 5: its TOW is the page start, g0 − 1 + 26.
            let w5 = page_word(&symbols, 13);
            assert_eq!(field(w5, 86, 20), (g0 as u128) + 25, "word 5 TOW");
            // Page 0 is the last page of the previous sub-frame: spare word.
            let w0 = page_word(&symbols, 0);
            assert_eq!(field(w0, 109, 20), (g0 as u128) - 1, "page 0 TOW");
        }
    }

    /// Sub-frame 1 starts the almanac at index 18 and every two sub-frames move
    /// three satellites on; odd sub-frames send words 7/8, even ones 9/10.
    #[test]
    fn almanac_rotates_every_two_subframes() {
        let msg = message();
        let svid = |g0: f64, page: usize, first_bit: u32| {
            field(page_word(&msg.frame_symbols(at(g0)), page), first_bit, 6)
        };
        assert_eq!(svid(G0_ODD, 4, 23), 19, "sub-frame 1, word 7 SVID1");
        assert_eq!(svid(G0_ODD + 60.0, 4, 23), 22, "sub-frame 3, word 7 SVID1");
        assert_eq!(svid(G0_EVEN, 4, 72), 21, "sub-frame 2, word 9 SVID3");
    }
}
