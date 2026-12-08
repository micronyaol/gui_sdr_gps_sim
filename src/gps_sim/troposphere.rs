//! Tropospheric path delay: Saastamoinen model with a standard atmosphere.
//!
//! Surface pressure and temperature follow the standard-atmosphere lapse with
//! receiver height, relative humidity is fixed at 70 %, and the zenith delay is
//! mapped to the slant direction with `1/cos(z)`.  The same model is used by the
//! C reference simulator.
//!
//! # References
//! - Saastamoinen, J. (1972), *Contributions to the theory of atmospheric
//!   refraction*, Bull. Géod. 105, pp. 279–298

use std::f64::consts::FRAC_PI_2;

/// Receiver heights (m) outside this range get no tropospheric delay.
const MIN_HEIGHT_M: f64 = -100.0;
const MAX_HEIGHT_M: f64 = 1.0e4;

/// Tropospheric path delay (m) for a satellite at `elevation_rad`.
///
/// Returns `0` when the receiver height is below −100 m or above 10 km, or the
/// satellite is at or below the horizon.
///
/// # Parameters
/// - `elevation_rad` — satellite elevation angle in radians.
/// - `lat_rad`       — receiver geodetic latitude in radians.
/// - `height_m`      — receiver altitude above the WGS-84 ellipsoid (m).
///
/// # Examples
/// ```
/// use gui_sdr_gps_sim::gps_sim::troposphere::tropospheric_delay;
/// let zenith = tropospheric_delay(90_f64.to_radians(), 0.9, 0.0);
/// assert!(zenith > 2.3 && zenith < 2.5, "zenith delay: {zenith:.2} m");
/// ```
pub fn tropospheric_delay(elevation_rad: f64, lat_rad: f64, height_m: f64) -> f64 {
    if !(MIN_HEIGHT_M..=MAX_HEIGHT_M).contains(&height_m) || elevation_rad <= 0.0 {
        return 0.0;
    }

    let hgt = height_m.max(0.0);

    // Standard atmosphere: pressure (hPa) and temperature (K) at the receiver.
    let pres = 1013.25 * (1.0 - 2.2557e-5 * hgt).powf(5.2568);
    let temp = 15.0 - 6.5e-3 * hgt + 273.16;

    // Partial pressure of water vapour (hPa) at 70 % relative humidity.
    let e = 6.108 * 0.7 * ((17.15 * temp - 4684.0) / (temp - 38.45)).exp();

    let z = FRAC_PI_2 - elevation_rad;
    let hydrostatic =
        0.002_276_8 * pres / (1.0 - 0.002_66 * (2.0 * lat_rad).cos() - 0.000_28 * hgt / 1.0e3);
    let wet = 0.002_277 * (1255.0 / temp + 0.05) * e;

    (hydrostatic + wet) / z.cos()
}

// ── Tests ─────────────────────────────────────────────────────────────────────

#[cfg(test)]
mod tests {
    use super::*;

    const LAT: f64 = 0.91; // ≈ 52°N

    #[test]
    fn zenith_delay_at_sea_level_is_about_two_and_a_half_metres() {
        let d = tropospheric_delay(FRAC_PI_2, LAT, 0.0);
        assert!((2.3..2.5).contains(&d), "zenith delay {d:.3} m");
    }

    #[test]
    fn delay_follows_one_over_cos_zenith_angle() {
        let zen = tropospheric_delay(FRAC_PI_2, LAT, 0.0);
        for el_deg in [10.0_f64, 30.0, 60.0] {
            let el = el_deg.to_radians();
            let d = tropospheric_delay(el, LAT, 0.0);
            let expected = zen / el.sin();
            assert!(
                (d - expected).abs() < 1e-9,
                "{el_deg}°: {d:.4} m vs {expected:.4} m"
            );
        }
    }

    #[test]
    fn delay_decreases_with_altitude() {
        let el = 45_f64.to_radians();
        let sea = tropospheric_delay(el, LAT, 0.0);
        let high = tropospheric_delay(el, LAT, 3000.0);
        assert!(high < sea, "{high:.3} m at 3 km vs {sea:.3} m at sea level");
        assert!(high > 0.0);
    }

    #[test]
    fn no_delay_outside_the_valid_range() {
        let el = 45_f64.to_radians();
        assert_eq!(tropospheric_delay(el, LAT, -100.5), 0.0, "below −100 m");
        assert_eq!(tropospheric_delay(el, LAT, 10_001.0), 0.0, "above 10 km");
        assert_eq!(tropospheric_delay(0.0, LAT, 0.0), 0.0, "on the horizon");
        assert_eq!(tropospheric_delay(-0.1, LAT, 0.0), 0.0, "below the horizon");
        assert!(
            tropospheric_delay(el, LAT, -50.0) > 0.0,
            "height −50 m is valid"
        );
    }
}
