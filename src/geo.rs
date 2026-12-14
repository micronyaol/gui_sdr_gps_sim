//! Coordinate conversion utilities and CSV output for GPS transmit points.

use std::{fs::File, io::Write as _, path::Path};

pub(crate) fn parse_lat_lon(lat: &str, lon: &str) -> Option<(f64, f64)> {
    let lat: f64 = lat.trim().parse().ok()?;
    let lon: f64 = lon.trim().parse().ok()?;
    ((-90.0..=90.0).contains(&lat) && (-180.0..=180.0).contains(&lon)).then_some((lat, lon))
}

/// Parses a comma-separated string of `f64` values.
///
/// # Errors
/// Returns an error if any token cannot be parsed as `f64`.
pub fn parse_coords(input: &str) -> Result<Vec<f64>, Box<dyn std::error::Error>> {
    let parsed: Result<Vec<f64>, _> = input.split(',').map(|s| s.trim().parse::<f64>()).collect();
    parsed.map_err(Into::into)
}

/// Converts geodetic LLA coordinates to ECEF (Earth-Centred Earth-Fixed).
///
/// Uses the WGS-84 ellipsoid. Returns `(X, Y, Z)` in metres.
pub fn lla_to_ecef(lat: f64, lon: f64, alt: f64) -> (f64, f64, f64) {
    const A: f64 = 6_378_137.0; // WGS-84 semi-major axis (m)
    const F: f64 = 1.0 / 298.257_223_563; // WGS-84 flattening
    const E2: f64 = 2.0 * F - F * F; // First eccentricity squared

    let lat_rad = lat.to_radians();
    let lon_rad = lon.to_radians();
    let cos_lat = lat_rad.cos();
    let sin_lat = lat_rad.sin();
    let n = A / (1.0 - E2 * sin_lat * sin_lat).sqrt(); // Prime vertical radius

    let x = (n + alt) * cos_lat * lon_rad.cos();
    let y = (n + alt) * cos_lat * lon_rad.sin();
    let z = (n * (1.0 - E2) + alt) * sin_lat;

    (x, y, z)
}

/// Converts LLA transmit points to ECEF and writes them to a CSV file.
///
/// Each row: `time_s, X, Y, Z` where `time_s` increments by 0.1 s per point.
/// Points are `[lon, lat, alt_m]`.
///
/// # Errors
/// Returns an error if the file cannot be created or written.
pub fn write_transmit_points_to_csv(
    transmit_points: &[[f64; 3]],
    path: &Path,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut file = File::create(path)?;

    for (index, point) in transmit_points.iter().enumerate() {
        let time_s = index as f64 * 0.1;
        let (x, y, z) = lla_to_ecef(point[1], point[0], point[2]);
        writeln!(file, "{time_s:.1},{x:.6},{y:.6},{z:.6}")?;
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{lla_to_ecef, parse_coords, parse_lat_lon, write_transmit_points_to_csv};
    use approx::assert_abs_diff_eq;

    #[test]
    fn latitude_and_longitude_must_be_finite_and_in_range() {
        assert_eq!(parse_lat_lon("-90", "180"), Some((-90.0, 180.0)));
        for (lat, lon) in [("91", "0"), ("0", "-181"), ("NaN", "0"), ("0", "inf")] {
            assert!(parse_lat_lon(lat, lon).is_none());
        }
    }

    #[test]
    fn parses_and_trims_comma_separated_coordinates() {
        assert_eq!(
            parse_coords(" 52.1, -1.2, 8 ").expect("valid coordinates"),
            vec![52.1, -1.2, 8.0]
        );
    }

    #[test]
    fn rejects_a_non_numeric_coordinate() {
        assert!(parse_coords("52.1, west").is_err());
    }

    #[test]
    fn converts_equatorial_origin_to_ecef() {
        let (x, y, z) = lla_to_ecef(0.0, 0.0, 0.0);
        assert_abs_diff_eq!(x, 6_378_137.0, epsilon = 1e-6);
        assert_abs_diff_eq!(y, 0.0, epsilon = 1e-6);
        assert_abs_diff_eq!(z, 0.0, epsilon = 1e-6);
    }

    #[test]
    fn csv_output_uses_tenth_second_steps_and_converts_lon_lat_order() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("points.csv");
        let points = [[0.0, 0.0, 0.0], [0.0, 0.0, 10.0]];

        write_transmit_points_to_csv(&points, &path).expect("CSV output");

        let csv = std::fs::read_to_string(path).expect("read CSV");
        assert_eq!(
            csv,
            "0.0,6378137.000000,0.000000,0.000000\n\
             0.1,6378147.000000,0.000000,0.000000\n"
        );
    }

    #[test]
    fn csv_output_reports_file_creation_errors() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("missing").join("points.csv");
        assert!(write_transmit_points_to_csv(&[], &path).is_err());
    }
}
