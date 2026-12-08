//! Galileo E1-B / E1-C spreading codes.
//!
//! The E1 primary codes are 4092-chip *memory codes* (Galileo OS SIS ICD
//! Annex C.7): they are published as tables, not produced by a shift-register
//! pair, so the tables live in [`super::galileo_codes`].  Each hex digit holds
//! four chips, MSB first; a set bit is chip value `-1` and a clear bit is `+1`.
//!
//! Both codes run at 1.023 Mcps, so one code period is **4 ms**, which is also
//! one I/NAV symbol (250 sps).  E1-C additionally carries the 25-chip CS25
//! secondary code, so one secondary period is 25 × 4 ms = 100 ms.

use super::galileo_codes::{E1B_HEX, E1C_HEX};

/// Galileo E1-B/C code length in chips.
pub const GALILEO_E1_CODE_LEN: usize = 4092;

/// CS25 secondary code length in chips (one chip per 4 ms code period).
pub const GALILEO_CS25_LEN: usize = 25;

/// E1-C secondary code CS25 (the 25 MSBs of hex `380AD90`), bipolar.
///
/// A `1` bit maps to `-1`, matching the primary-code convention.
pub const CS25: [i8; GALILEO_CS25_LEN] = [
    1, 1, -1, -1, -1, 1, 1, 1, 1, 1, 1, 1, -1, 1, -1, 1, -1, -1, 1, -1, -1, 1, 1, -1, 1,
];

/// Generate the Galileo E1-B (data) primary code for `prn` (1–36).
///
/// Returns 4092 bipolar ±1 chips.  PRNs outside 1–36 are clamped.
#[must_use]
pub fn generate_e1b(prn: u8) -> [i8; GALILEO_E1_CODE_LEN] {
    expand(table_entry(&E1B_HEX, prn))
}

/// Generate the Galileo E1-C (pilot) primary code for `prn` (1–36).
///
/// Returns 4092 bipolar ±1 chips.  PRNs outside 1–36 are clamped.
#[must_use]
pub fn generate_e1c(prn: u8) -> [i8; GALILEO_E1_CODE_LEN] {
    expand(table_entry(&E1C_HEX, prn))
}

fn table_entry<'a>(table: &'a [&'a str; 36], prn: u8) -> &'a str {
    let idx = usize::from(prn.saturating_sub(1)).min(35);
    table.get(idx).copied().unwrap_or_default()
}

/// Expand a 1023-digit hex string into 4092 bipolar chips.
fn expand(hex: &str) -> [i8; GALILEO_E1_CODE_LEN] {
    let mut code = [1i8; GALILEO_E1_CODE_LEN];
    for (k, digit) in hex.chars().filter_map(|c| c.to_digit(16)).enumerate() {
        for i in 0..4 {
            if let Some(chip) = code.get_mut(4 * k + i) {
                *chip = if digit & (8 >> i) != 0 { -1 } else { 1 };
            }
        }
    }
    code
}

#[cfg(test)]
#[expect(
    clippy::indexing_slicing,
    reason = "test code indexes fixed-size code tables with literal indices"
)]
mod tests {
    use super::*;

    /// Periodic autocorrelation at `lag` between two codes.
    fn corr(a: &[i8], b: &[i8], lag: usize) -> i32 {
        let n = a.len();
        (0..n)
            .map(|i| i32::from(a[i]) * i32::from(b[(i + lag) % n]))
            .sum()
    }

    /// Every table entry must hold exactly 1023 digits, else the code is truncated
    /// and the tail silently stays at the +1 fill value.
    #[test]
    fn tables_are_complete() {
        for prn in 1u8..=36 {
            for table in [&E1B_HEX, &E1C_HEX] {
                let hex = table_entry(table, prn);
                assert_eq!(hex.len(), GALILEO_E1_CODE_LEN / 4, "PRN {prn}");
                assert!(hex.chars().all(|c| c.is_ascii_hexdigit()), "PRN {prn}");
            }
        }
    }

    /// ICD Annex C.7 lists E1-B PRN 1 as `F5D710...`: 1111 0101 1101 0111.
    #[test]
    fn e1b_prn1_matches_icd_prefix() {
        let code = generate_e1b(1);
        let expected: [i8; 16] = [-1, -1, -1, -1, 1, -1, 1, -1, -1, -1, 1, -1, 1, -1, -1, -1];
        assert_eq!(&code[..16], &expected);
    }

    /// A mis-transcribed digit would break these: a ranging code has a sharp
    /// autocorrelation peak and low cross-correlation with every other PRN.
    #[test]
    fn codes_have_sharp_correlation() {
        let b1 = generate_e1b(1);
        let c1 = generate_e1c(1);
        assert_eq!(corr(&b1, &b1, 0), GALILEO_E1_CODE_LEN as i32);
        for lag in (1..GALILEO_E1_CODE_LEN).step_by(37) {
            assert!(corr(&b1, &b1, lag).abs() < 400, "E1-B auto lag {lag}");
            assert!(corr(&c1, &c1, lag).abs() < 400, "E1-C auto lag {lag}");
        }
        for prn in 2u8..=36 {
            let other = generate_e1b(prn);
            assert!(corr(&b1, &other, 0).abs() < 400, "E1-B 1 x {prn}");
            assert!(corr(&b1, &generate_e1c(prn), 0).abs() < 400);
        }
        assert!(corr(&b1, &c1, 0).abs() < 400, "E1-B x E1-C");
    }

    /// Every chip must be exactly ±1 and the codes must differ per PRN.
    #[test]
    fn codes_are_bipolar_and_distinct() {
        for prn in 1u8..=36 {
            let b = generate_e1b(prn);
            assert!(b.iter().all(|&c| c == 1 || c == -1), "PRN {prn}");
            assert_ne!(b, generate_e1c(prn), "E1-B == E1-C for PRN {prn}");
        }
        assert_ne!(generate_e1b(1), generate_e1b(2));
    }

    /// CS25 is `0011 1000 0000 1010 1101 1001 0` in the ICD's 0/1 notation.
    #[test]
    fn cs25_matches_icd_bits() {
        let bits = "0011100000001010110110010";
        for (i, ch) in bits.chars().enumerate() {
            let expected = if ch == '1' { -1 } else { 1 };
            assert_eq!(CS25[i], expected, "CS25 chip {i}");
        }
    }

    /// Out-of-range PRNs are clamped and must not panic.
    #[test]
    fn out_of_range_prn_clamped() {
        assert_eq!(generate_e1b(0), generate_e1b(1));
        assert_eq!(generate_e1c(200), generate_e1c(36));
    }
}
