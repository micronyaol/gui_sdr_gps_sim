//! HTTP client for the public `BRouter` routing API.

use super::geojson::GeoJson;

type RouteCoordinates = (Vec<f64>, Vec<f64>, Vec<f64>);

/// Fetches a route from the public `BRouter` routing API.
///
/// * `profile` — `BRouter` profile (e.g. `"trekking"`, `"fastbike"`, `"car-fast"`).
///
/// Returns `(lon, lat, ele, geojson_text)` where the first three are separate
/// coordinate vectors for [`super::segment::segmentize`] and `geojson_text`
/// is the raw `GeoJSON` response body for saving to disk.
///
/// # Errors
/// Returns an error if the HTTP request fails or the response cannot be
/// decoded as valid `GeoJSON`.
pub async fn get_brouter_route(
    route_points: Vec<[f64; 2]>,
    profile: &str,
) -> Result<(Vec<f64>, Vec<f64>, Vec<f64>, String), Box<dyn std::error::Error>> {
    let lonlats = route_points
        .iter()
        .map(|[lon, lat]| format!("{lon},{lat}"))
        .collect::<Vec<_>>()
        .join("|");

    let mut url = reqwest::Url::parse("https://brouter.de/brouter")?;
    url.query_pairs_mut()
        .append_pair("lonlats", &lonlats)
        .append_pair("profile", profile)
        .append_pair("alternativeidx", "0")
        .append_pair("format", "geojson");

    let response = reqwest::Client::new().get(url).send().await?;

    let status = response.status();
    let text = response.text().await?;
    if !status.is_success() {
        return Err(format!("BRouter request failed ({status}): {text}").into());
    }

    let (lon, lat, ele) = parse_route_geojson(&text)?;
    Ok((lon, lat, ele, text))
}

fn parse_route_geojson(text: &str) -> Result<RouteCoordinates, Box<dyn std::error::Error>> {
    let geojson: GeoJson = serde_json::from_str(text)
        .map_err(|e| format!("Failed to parse BRouter GeoJSON response: {e}"))?;

    let mut lon = Vec::new();
    let mut lat = Vec::new();
    let mut ele = Vec::new();

    for feature in &geojson.features {
        for coord in &feature.geometry.coordinates {
            lon.push(coord[0]);
            lat.push(coord[1]);
            ele.push(coord[2]);
        }
    }

    if lon.len() < 2 {
        return Err("BRouter returned fewer than two route coordinates.".into());
    }

    Ok((lon, lat, ele))
}

#[cfg(test)]
mod tests {
    use super::parse_route_geojson;

    #[test]
    fn parses_brouter_geojson_coordinates_with_elevation() {
        let response = r#"{
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "properties": {"name": "brouter_trekking_0"},
                "geometry": {
                    "type": "LineString",
                    "coordinates": [[13.4, 52.5, 35.0], [13.5, 52.6, 42.0]]
                }
            }]
        }"#;

        let (lon, lat, ele) = parse_route_geojson(response).expect("valid BRouter GeoJSON");
        assert_eq!(lon, [13.4, 13.5]);
        assert_eq!(lat, [52.5, 52.6]);
        assert_eq!(ele, [35.0, 42.0]);
    }

    #[test]
    fn rejects_brouter_geojson_without_a_route() {
        let response = r#"{"type":"FeatureCollection","features":[]}"#;
        assert!(parse_route_geojson(response).is_err());
    }
}
