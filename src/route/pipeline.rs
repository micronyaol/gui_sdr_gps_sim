//! Async pipeline that fetches a route, segments it, and writes the output CSV.

use std::path::{Path, PathBuf};

use super::{brouter::get_brouter_route, segment::segmentize};
use crate::geo::write_transmit_points_to_csv;

/// Runs the full route-generation pipeline.
///
/// 1. Fetches a route from the public `BRouter` API.
/// 2. Splits the route into segments and generates GPS transmit points.
/// 3. Writes transmit points to `{route_name}.csv`.
/// 4. Writes the raw route geometry to `{route_name}.geojson`.
///
/// Returns the total number of transmit points written.
///
/// # Errors
/// Returns a human-readable error string on any failure.
pub async fn run_pipeline(
    route_points: Vec<[f64; 2]>,
    velocity: f64,
    route_name: String,
    profile: String,
) -> Result<usize, String> {
    validate_route_name(&route_name)?;
    let (lon, lat, ele, geojson_text) = get_brouter_route(route_points, &profile)
        .await
        .map_err(|e| e.to_string())?;

    let segments = segmentize(&lon, &lat, &ele, velocity)?;

    let all_points: Vec<[f64; 3]> = segments
        .iter()
        .flat_map(|seg| seg.transmit_points.iter().copied())
        .collect();

    let count = all_points.len();

    let out_dir = crate::paths::route_dir()?;
    write_route_outputs(&out_dir, &route_name, &all_points, &geojson_text)?;

    Ok(count)
}

/// Runs the route-generation pipeline using a `GeoJSON` file from disk instead of
/// calling the `BRouter` API.
///
/// Supports both 2-D (`[lon, lat]`) and 3-D (`[lon, lat, elevation_m]`) coordinate
/// arrays; missing elevation values default to `0.0`.
///
/// 1. Reads and parses the `GeoJSON` file.
/// 2. Extracts coordinate vectors.
/// 3. Segments the route and generates GPS transmit points.
/// 4. Writes transmit points to `{route_name}.csv`.
/// 5. Copies the source `GeoJSON` to `{route_name}.geojson`.
///
/// Returns the total number of transmit points written.
///
/// # Errors
/// Returns a human-readable error string on any I/O, parse, or segmentation failure.
pub async fn run_pipeline_from_geojson(
    path: PathBuf,
    velocity: f64,
    route_name: String,
) -> Result<usize, String> {
    validate_route_name(&route_name)?;
    let text =
        std::fs::read_to_string(&path).map_err(|e| format!("Read '{}': {e}", path.display()))?;

    let json: serde_json::Value =
        serde_json::from_str(&text).map_err(|e| format!("Parse GeoJSON: {e}"))?;

    let mut lon: Vec<f64> = Vec::new();
    let mut lat: Vec<f64> = Vec::new();
    let mut ele: Vec<f64> = Vec::new();

    // Locate coordinate arrays: FeatureCollection → Feature → bare Geometry.
    let coord_arrays: Vec<&Vec<serde_json::Value>> =
        if let Some(features) = json.get("features").and_then(|f| f.as_array()) {
            features
                .iter()
                .filter_map(|f| {
                    f.pointer("/geometry/coordinates")
                        .and_then(serde_json::Value::as_array)
                })
                .collect()
        } else if let Some(coords) = json
            .pointer("/geometry/coordinates")
            .and_then(serde_json::Value::as_array)
        {
            vec![coords]
        } else if let Some(coords) = json
            .pointer("/coordinates")
            .and_then(serde_json::Value::as_array)
        {
            vec![coords]
        } else {
            return Err("No coordinate data found in GeoJSON.".to_owned());
        };

    for coords in coord_arrays {
        for pt in coords {
            let arr = pt
                .as_array()
                .ok_or_else(|| "Coordinate entry is not a JSON array.".to_owned())?;
            lon.push(
                arr.first()
                    .and_then(serde_json::Value::as_f64)
                    .ok_or_else(|| "Coordinate missing longitude.".to_owned())?,
            );
            lat.push(
                arr.get(1)
                    .and_then(serde_json::Value::as_f64)
                    .ok_or_else(|| "Coordinate missing latitude.".to_owned())?,
            );
            ele.push(
                arr.get(2)
                    .and_then(serde_json::Value::as_f64)
                    .unwrap_or(0.0),
            );
        }
    }

    if lon.is_empty() {
        return Err("GeoJSON contains no coordinates.".to_owned());
    }

    let segments = segmentize(&lon, &lat, &ele, velocity)?;

    let all_points: Vec<[f64; 3]> = segments
        .iter()
        .flat_map(|seg| seg.transmit_points.iter().copied())
        .collect();

    let count = all_points.len();

    let out_dir = crate::paths::route_dir()?;
    write_route_outputs(&out_dir, &route_name, &all_points, &text)?;

    Ok(count)
}

fn write_route_outputs(
    out_dir: &Path,
    route_name: &str,
    points: &[[f64; 3]],
    geojson_text: &str,
) -> Result<(), String> {
    validate_route_name(route_name)?;
    let csv_path = out_dir.join(format!("{route_name}.csv"));
    write_transmit_points_to_csv(points, &csv_path).map_err(|e| e.to_string())?;

    let geojson_path = out_dir.join(format!("{route_name}.geojson"));
    std::fs::write(&geojson_path, geojson_text).map_err(|e| e.to_string())
}

pub(crate) fn validate_route_name(name: &str) -> Result<(), String> {
    let stem = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let reserved = ["CON", "PRN", "AUX", "NUL"]
        .iter()
        .any(|device| stem.eq_ignore_ascii_case(device))
        || ["COM", "LPT"].iter().any(|prefix| {
            stem.get(..3)
                .is_some_and(|s| s.eq_ignore_ascii_case(prefix))
                && matches!(
                    stem.get(3..),
                    Some("1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
                )
        });
    if name.trim().is_empty()
        || name == "."
        || name == ".."
        || name.ends_with([' ', '.'])
        || reserved
        || name.chars().any(|c| {
            c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|')
        })
    {
        return Err("Route name must be a valid file name without path separators.".to_owned());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{run_pipeline_from_geojson, validate_route_name, write_route_outputs};

    #[test]
    fn route_names_cannot_escape_the_output_directory() {
        for name in [
            "",
            "..",
            "../outside",
            r"..\outside",
            "C:outside",
            "nul",
            "CON.txt",
            "com1",
            "LPT²",
            "name.",
            "name ",
        ] {
            assert!(validate_route_name(name).is_err());
        }
        assert!(validate_route_name("City route").is_ok());
        assert!(validate_route_name("COM10").is_ok());
    }

    #[tokio::test]
    async fn geojson_pipeline_reports_read_and_parse_errors() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let missing = dir.path().join("missing.geojson");
        let read_error = run_pipeline_from_geojson(missing, 3.0, "route".to_owned())
            .await
            .expect_err("missing source should fail");
        assert!(read_error.starts_with("Read '"));

        let malformed = dir.path().join("malformed.geojson");
        std::fs::write(&malformed, "{").expect("write malformed GeoJSON");
        let parse_error = run_pipeline_from_geojson(malformed, 3.0, "route".to_owned())
            .await
            .expect_err("malformed source should fail");
        assert!(parse_error.starts_with("Parse GeoJSON:"));
    }

    #[tokio::test]
    async fn geojson_pipeline_reports_missing_or_incomplete_coordinates() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("route.geojson");
        std::fs::write(&path, "{}").expect("write GeoJSON without coordinates");
        let missing_error = run_pipeline_from_geojson(path.clone(), 3.0, "route".to_owned())
            .await
            .expect_err("missing coordinates should fail");
        assert_eq!(missing_error, "No coordinate data found in GeoJSON.");

        std::fs::write(&path, r#"{"coordinates":[[4.0]]}"#).expect("write incomplete coordinates");
        let coordinate_error = run_pipeline_from_geojson(path, 3.0, "route".to_owned())
            .await
            .expect_err("incomplete coordinate should fail");
        assert_eq!(coordinate_error, "Coordinate missing latitude.");
    }

    #[test]
    fn route_outputs_write_csv_and_preserve_geojson() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let geojson = r#"{"type":"LineString","coordinates":[[0,0,0]]}"#;

        write_route_outputs(dir.path(), "sample", &[[0.0, 0.0, 0.0]], geojson)
            .expect("write route outputs");

        let csv = std::fs::read_to_string(dir.path().join("sample.csv")).expect("read CSV");
        assert!(csv.starts_with("0.0,6378137.000000,0.000000,0.000000"));
        assert_eq!(
            std::fs::read_to_string(dir.path().join("sample.geojson")).expect("read GeoJSON"),
            geojson
        );
    }

    #[test]
    fn route_output_errors_are_returned() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let missing = dir.path().join("missing");

        assert!(write_route_outputs(&missing, "sample", &[], "{}").is_err());
    }
}
