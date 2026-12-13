//! Route library — scans `route/` for `CSV` route files and persists metadata
//! to `library.json`.

use std::path::{Path, PathBuf};

/// A single entry in the route library.
#[derive(serde::Serialize, serde::Deserialize, Clone, Debug, Default)]
pub struct RouteEntry {
    /// File stem of the route (`{name}.csv` / `{name}.geojson`).
    pub name: String,
    /// Route length in metres, extracted from the companion `GeoJSON` file.
    pub distance_m: f64,
    /// Simulation duration in seconds (`csv_lines × 0.1 s`).
    pub duration_s: f64,
    /// Average velocity in km/h (`distance_m / duration_s × 3.6`).
    pub velocity_kmh: f64,
}

/// Returns the path to `library.json` inside the `route/` directory.
///
/// # Errors
/// Propagates any error from [`crate::paths::route_dir`].
pub fn library_path() -> Result<PathBuf, String> {
    crate::paths::route_dir().map(|d| d.join("library.json"))
}

/// Reads and deserialises `library.json`.
/// Returns an empty `Vec` if the file does not exist or cannot be parsed.
pub fn load_library(path: &Path) -> Vec<RouteEntry> {
    let Ok(text) = std::fs::read_to_string(path) else {
        return Vec::new();
    };
    serde_json::from_str(&text).unwrap_or_default()
}

/// Serialises `entries` and writes them to `path`.
pub fn save_library(path: &Path, entries: &[RouteEntry]) {
    match serde_json::to_string_pretty(entries) {
        Ok(text) => {
            if let Err(e) = std::fs::write(path, text) {
                log::warn!("Failed to write library.json: {e}");
            }
        }
        Err(e) => log::warn!("Failed to serialise library: {e}"),
    }
}

/// Scans `route_dir` for `.csv` files whose stem is absent from `existing`,
/// extracts metadata from the companion `.geojson`, and returns the new entries.
pub fn scan_new_routes(route_dir: &Path, existing: &[RouteEntry]) -> Vec<RouteEntry> {
    let existing_names: std::collections::HashSet<&str> =
        existing.iter().map(|e| e.name.as_str()).collect();

    let dir_iter = match std::fs::read_dir(route_dir) {
        Ok(it) => it,
        Err(e) => {
            log::warn!("Cannot read route dir: {e}");
            return Vec::new();
        }
    };

    let mut new_entries: Vec<RouteEntry> = Vec::new();

    for entry in dir_iter.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("csv") {
            continue;
        }
        let name = match path.file_stem().and_then(|s| s.to_str()) {
            Some(n) => n.to_owned(),
            None => continue,
        };
        if existing_names.contains(name.as_str()) {
            continue;
        }

        let csv_text = match std::fs::read_to_string(&path) {
            Ok(t) => t,
            Err(e) => {
                log::warn!("Cannot read {}: {e}", path.display());
                continue;
            }
        };
        #[expect(
            clippy::cast_precision_loss,
            reason = "line counts are small enough that f64 precision is sufficient"
        )]
        let duration_s = csv_text.lines().filter(|l| !l.trim().is_empty()).count() as f64 * 0.1;

        let geojson_path = route_dir.join(format!("{name}.geojson"));
        let distance_m = extract_distance(&geojson_path);

        let velocity_kmh = if duration_s > 0.0 {
            (distance_m / duration_s) * 3.6
        } else {
            0.0
        };

        new_entries.push(RouteEntry {
            name,
            distance_m,
            duration_s,
            velocity_kmh,
        });
    }

    new_entries
}

/// Attempts to read the total route length in metres from a `GeoJSON` file.
///
/// First tries the `BRouter` `track-length` property or the legacy ORS summary
/// field; falls back to a haversine sum over the `LineString` coordinates.
fn extract_distance(path: &Path) -> f64 {
    let Ok(text) = std::fs::read_to_string(path) else {
        return 0.0;
    };
    let Ok(json) = serde_json::from_str::<serde_json::Value>(&text) else {
        return 0.0;
    };

    distance_from_geojson(&json)
}

fn distance_from_geojson(json: &serde_json::Value) -> f64 {
    // BRouter returns track-length as a string; ORS used a numeric summary.
    let brouter_distance = json
        .pointer("/features/0/properties/track-length")
        .and_then(|value| {
            value.as_f64().or_else(|| {
                let distance = value.as_str()?;
                distance.parse::<f64>().ok()
            })
        });
    let legacy_ors_distance = json
        .pointer("/features/0/properties/summary/distance")
        .and_then(serde_json::Value::as_f64);
    if let Some(dist) = brouter_distance.or(legacy_ors_distance) {
        return dist;
    }

    // Fall back: compute haversine sum over the coordinate array.
    let Some(coords) = json
        .pointer("/features/0/geometry/coordinates")
        .or_else(|| json.pointer("/geometry/coordinates"))
        .or_else(|| json.pointer("/coordinates"))
        .and_then(serde_json::Value::as_array)
    else {
        return 0.0;
    };

    let mut total = 0.0;
    for pair in coords.windows(2) {
        if let [a, b] = pair {
            let a_lon = a.get(0).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let a_lat = a.get(1).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let b_lon = b.get(0).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            let b_lat = b.get(1).and_then(serde_json::Value::as_f64).unwrap_or(0.0);
            total += haversine_m(a_lat, a_lon, b_lat, b_lon);
        }
    }
    total
}

/// Haversine distance between two WGS-84 points, in metres.
fn haversine_m(lat1: f64, lon1: f64, lat2: f64, lon2: f64) -> f64 {
    const R: f64 = 6_371_000.0;
    let d_lat = (lat2 - lat1).to_radians();
    let d_lon = (lon2 - lon1).to_radians();
    let a = (d_lat / 2.0).sin().powi(2)
        + lat1.to_radians().cos() * lat2.to_radians().cos() * (d_lon / 2.0).sin().powi(2);
    R * 2.0 * a.sqrt().atan2((1.0 - a).sqrt())
}

#[cfg(test)]
mod tests {
    use super::{RouteEntry, distance_from_geojson, load_library, save_library, scan_new_routes};

    #[test]
    fn reads_brouter_track_length() {
        let geojson = serde_json::json!({
            "type": "FeatureCollection",
            "features": [{
                "properties": {"track-length": "1817"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[13.4, 52.5, 35.0], [13.5, 52.6, 42.0]]
                }
            }]
        });

        assert_eq!(distance_from_geojson(&geojson), 1817.0);
    }

    #[test]
    fn library_entries_round_trip_through_json() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("library.json");
        let entries = vec![RouteEntry {
            name: "loop".to_owned(),
            distance_m: 100.0,
            duration_s: 10.0,
            velocity_kmh: 36.0,
        }];

        save_library(&path, &entries);

        let loaded = load_library(&path);
        assert_eq!(loaded.len(), 1);
        let entry = loaded.first().expect("saved entry");
        assert_eq!(entry.name, "loop");
        assert_eq!(entry.distance_m, 100.0);
        assert_eq!(entry.duration_s, 10.0);
        assert_eq!(entry.velocity_kmh, 36.0);
    }

    #[test]
    fn missing_or_invalid_library_files_load_as_empty() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let path = dir.path().join("library.json");
        assert!(load_library(&path).is_empty());

        std::fs::write(&path, "{").expect("write invalid JSON");
        assert!(load_library(&path).is_empty());
    }

    #[test]
    fn route_scan_calculates_metadata_and_skips_existing_entries() {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::write(dir.path().join("loop.csv"), "point 1\npoint 2\n\n")
            .expect("write route CSV");
        std::fs::write(
            dir.path().join("loop.geojson"),
            r#"{"features":[{"properties":{"track-length":"100"}}]}"#,
        )
        .expect("write route GeoJSON");
        std::fs::write(dir.path().join("notes.txt"), "not a route").expect("write unrelated file");

        let entries = scan_new_routes(dir.path(), &[]);

        assert_eq!(entries.len(), 1);
        let entry = entries.first().expect("scanned route");
        assert_eq!(entry.name, "loop");
        assert_eq!(entry.distance_m, 100.0);
        assert_eq!(entry.duration_s, 0.2);
        assert_eq!(entry.velocity_kmh, 1_800.0);

        let existing = vec![RouteEntry {
            name: "loop".to_owned(),
            ..RouteEntry::default()
        }];
        assert!(scan_new_routes(dir.path(), &existing).is_empty());
    }

    #[test]
    fn route_scan_uses_geometry_when_distance_metadata_is_missing() {
        let dir = tempfile::tempdir().expect("temporary directory");
        std::fs::write(dir.path().join("track.csv"), "one\n").expect("write route CSV");
        std::fs::write(
            dir.path().join("track.geojson"),
            r#"{"geometry":{"coordinates":[[0,0],[0.001,0]]}}"#,
        )
        .expect("write route GeoJSON");

        let entries = scan_new_routes(dir.path(), &[]);

        let entry = entries.first().expect("scanned route");
        assert!(entry.distance_m > 100.0 && entry.distance_m < 120.0);
        assert!(entry.velocity_kmh > 0.0);
    }
}
