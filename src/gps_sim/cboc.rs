//! Galileo E1 CBOC(6,1,1/11) sub-carrier lookup tables.
//!
//! E1-B and E1-C carry the same two sub-carriers with opposite sign on the
//! BOC(6,1) term:
//!
//! ```text
//! E1-B:  α·sc(1,1) + β·sc(6,1)      E1-C:  α·sc(1,1) − β·sc(6,1)
//! α = √(1 − β²),  β = √(1/11)
//! ```
//!
//! At the IQ sample rate `fs` a sample is the average of the waveform over one
//! sample period, i.e. a window `w = 1.023e6 / fs` chips wide. Because a window
//! can straddle a chip boundary and the sub-carriers have 12 slots per chip,
//! each table is indexed by the sample's position inside its chip
//! (`NB` bins) and by which chip the window overlaps (previous, current, next).
//! Tables are built once per run and shared by every Galileo channel.
//!
//! The BOC(6,1) term only exists when the sample rate can represent it
//! ([`GAL_CBOC_MIN_FS`]); below that `β = 0` and the waveform degrades to an
//! integrated BOC(1,1).

use super::types::consts::GAL_CBOC_MIN_FS;

/// Number of bins per chip in the lookup tables.
pub const NB: usize = 2048;

/// Slots per chip of the BOC(6,1) sub-carrier (12 half-periods).
const SLOTS: usize = 12;

/// Power fraction of the BOC(6,1) term: `β² = 1/11`.
const BETA_SQ: f64 = 1.0 / 11.0;

type Table = Box<[[f32; NB]; 3]>;

/// Precomputed CBOC sub-carrier averages for one sample rate.
#[derive(Debug, Clone)]
pub struct CbocTables {
    /// E1-B (data) sub-carrier; row 0 = previous chip, 1 = current, 2 = next.
    pub b: Table,
    /// E1-C (pilot) sub-carrier, same layout.
    pub c: Table,
    /// Number of bins at each chip edge where a neighbouring chip contributes.
    pub edge: usize,
    /// BOC(6,1) amplitude β actually used (`0` below [`GAL_CBOC_MIN_FS`]).
    pub beta: f64,
}

impl CbocTables {
    /// Build the tables for IQ sample rate `sample_rate` (Hz).
    ///
    /// Logs a warning and drops the BOC(6,1) term when the rate is below
    /// [`GAL_CBOC_MIN_FS`].
    pub fn new(sample_rate: f64) -> Self {
        let beta = if sample_rate >= GAL_CBOC_MIN_FS {
            BETA_SQ.sqrt()
        } else {
            log::warn!(
                "Galileo E1 at {:.2} MSPS: below {:.3} MSPS the BOC(6,1) term of CBOC(6,1,1/11) \
                 is dropped and the signal degrades to BOC(1,1).",
                sample_rate / 1e6,
                GAL_CBOC_MIN_FS / 1e6,
            );
            0.0
        };
        Self::with_beta(super::types::consts::CHIP_RATE_GALILEO / sample_rate, beta)
    }

    /// Build the tables for a window of `w` chips and BOC(6,1) amplitude `beta`.
    #[expect(
        clippy::large_stack_arrays,
        reason = "built once per run; the tables are boxed immediately"
    )]
    pub fn with_beta(w: f64, beta: f64) -> Self {
        let alpha = (1.0 - beta * beta).sqrt();
        let mut b: Table = Box::new([[0.0; NB]; 3]);
        let mut c: Table = Box::new([[0.0; NB]; 3]);

        for n in 0..NB {
            // Sample window [x0, x1] in chip units relative to the current chip.
            let x0 = (n as f64 + 0.5) / NB as f64 - 0.5 * w;
            let x1 = x0 + w;
            for j in 0..3 {
                let (mut a1, mut a6) = (0.0, 0.0);
                for k in 0..SLOTS {
                    let s0 = (j as f64 - 1.0) + k as f64 / SLOTS as f64;
                    let s1 = s0 + 1.0 / SLOTS as f64;
                    let len = s1.min(x1) - s0.max(x0);
                    if len > 0.0 {
                        // BOC(1,1): + in the first half of the chip, − in the second.
                        a1 += if k < SLOTS / 2 { len } else { -len };
                        // BOC(6,1): alternates every slot.
                        a6 += if k % 2 == 1 { -len } else { len };
                    }
                }
                if let (Some(rb), Some(rc)) = (b.get_mut(j), c.get_mut(j)) {
                    if let (Some(sb), Some(sc)) = (rb.get_mut(n), rc.get_mut(n)) {
                        *sb = ((alpha * a1 + beta * a6) / w) as f32;
                        *sc = ((alpha * a1 - beta * a6) / w) as f32;
                    }
                }
            }
        }

        let edge = (0.5 * w * NB as f64).ceil() as usize + 1;
        Self { b, c, edge, beta }
    }

    /// Table value at row `j`, bin `n` for the data (`B`) or pilot (`C`) component.
    #[inline]
    pub fn lookup(table: &Table, j: usize, n: usize) -> f64 {
        table
            .get(j)
            .and_then(|row| row.get(n))
            .map_or(0.0, |&v| f64::from(v))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mean square of the sub-carrier over one chip, sampled at `fs`.
    fn power(tables: &CbocTables, which_c: bool) -> f64 {
        let t = if which_c { &tables.c } else { &tables.b };
        let sum: f64 = (0..NB).map(|n| CbocTables::lookup(t, 1, n).powi(2)).sum();
        sum / NB as f64
    }

    /// With an infinitesimal window the tables are the exact waveforms:
    /// ±1 BOC(1,1) at β = 0, and α·sc1 ± β·sc6 with the BOC(6,1) share β² = 1/11.
    #[test]
    fn point_sampled_power_split_is_one_eleventh() {
        let none = CbocTables::with_beta(1e-6, 0.0);
        assert!((power(&none, false) - 1.0).abs() < 1e-3, "BOC(1,1) only");

        let beta = BETA_SQ.sqrt();
        let full = CbocTables::with_beta(1e-6, beta);
        // Both components keep unit total power: α² + β² = 1.
        assert!((power(&full, false) - 1.0).abs() < 2e-3, "E1-B power");
        assert!((power(&full, true) - 1.0).abs() < 2e-3, "E1-C power");

        // B − C = 2β·sc(6,1): its power is 4β² = 4/11.
        let diff: f64 = (0..NB)
            .map(|n| {
                (CbocTables::lookup(&full.b, 1, n) - CbocTables::lookup(&full.c, 1, n)).powi(2)
            })
            .sum::<f64>()
            / NB as f64;
        assert!((diff - 4.0 * BETA_SQ).abs() < 5e-3, "BOC(6,1) power {diff}");
    }

    /// B and C share the BOC(1,1) part and differ only in the sign of the
    /// BOC(6,1) part, so (B + C)/2 must be independent of β.
    #[test]
    fn sum_of_b_and_c_is_the_boc11_term() {
        let w = 1.023e6 / 15e6;
        let with = CbocTables::with_beta(w, BETA_SQ.sqrt());
        let alpha = (1.0 - BETA_SQ).sqrt();
        let without = CbocTables::with_beta(w, 0.0);
        for n in (0..NB).step_by(37) {
            for j in 0..3 {
                let mid =
                    0.5 * (CbocTables::lookup(&with.b, j, n) + CbocTables::lookup(&with.c, j, n));
                let boc = CbocTables::lookup(&without.b, j, n);
                assert!((mid - alpha * boc).abs() < 1e-5, "row {j} bin {n}");
            }
        }
    }

    /// Windows only reach into a neighbouring chip within `edge` bins of the
    /// boundary; further inside, the neighbour rows must be zero.
    #[test]
    fn neighbour_rows_vanish_away_from_chip_edges() {
        let t = CbocTables::new(15e6);
        assert!(t.beta > 0.0);
        for n in t.edge..NB - t.edge {
            assert_eq!(CbocTables::lookup(&t.b, 0, n), 0.0, "prev row, bin {n}");
            assert_eq!(CbocTables::lookup(&t.b, 2, n), 0.0, "next row, bin {n}");
        }
        assert_ne!(
            CbocTables::lookup(&t.b, 0, 0),
            0.0,
            "prev row at chip start"
        );
        assert_ne!(
            CbocTables::lookup(&t.b, 2, NB - 1),
            0.0,
            "next row at chip end"
        );
    }

    /// Below the CBOC minimum rate the BOC(6,1) term is dropped.
    #[test]
    fn low_sample_rates_drop_the_boc61_term() {
        assert_eq!(CbocTables::new(10e6).beta, 0.0);
        assert!(CbocTables::new(GAL_CBOC_MIN_FS).beta > 0.0);
    }
}
