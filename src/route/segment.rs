//! Route segmentation and GPS transmit-point generation.

use geo::{Distance as _, Geodesic, InterpolatePoint as _, Point};

const MAX_TRANSMIT_POINTS: usize = 5_000_000;

/// A processed route segment with pre-computed GPS transmit positions.
///
/// Each segment spans two consecutive route coordinates. Transmit points
/// are evenly spaced along the geodesic at 0.1-second intervals.
#[expect(
    dead_code,
    reason = "fields available for future features (logging, visualisation)"
)]
#[derive(Debug, Clone)]
pub struct Segment {
    pub segment_id: i32,
    pub start_point: Point,
    pub start_elevation: f64,
    pub end_point: Point,
    pub end_elevation: f64,
    /// Geodesic length of this segment in metres.
    pub segment_distance: f64,
    /// Speed in m/s used to compute transmit-point spacing.
    pub velocity: f64,
    /// Distance between consecutive transmit points in metres.
    pub transmit_point_distance: f64,
    /// Pre-computed transmit positions as `[lon, lat, elevation_m]`.
    pub transmit_points: Vec<[f64; 3]>,
}

/// Splits a coordinate sequence into segments with GPS transmit points.
///
/// `segment_velocity` is in km/h. Points are spaced `velocity / 36` metres
/// apart, which equals one position every 0.1 s at that speed.
///
/// A **carry** value is maintained across segment boundaries so that transmit
/// points are evenly spaced over the whole route, not reset at every route
/// coordinate. Without this, segments shorter than one step (common in dense
/// urban routes) produce zero points and are skipped instantly, causing the
/// effective speed to be much higher than configured.
///
/// Returns an empty `Vec` when fewer than two coordinate points are supplied.
///
/// # Errors
/// Returns an error when the speed cannot produce a positive finite step or the
/// route exceeds five million transmit points.
pub fn segmentize(
    lon: &[f64],
    lat: &[f64],
    ele: &[f64],
    segment_velocity: f64,
) -> Result<Vec<Segment>, String> {
    segmentize_with_limit(lon, lat, ele, segment_velocity, MAX_TRANSMIT_POINTS)
}

#[expect(
    clippy::indexing_slicing,
    reason = "loop bounds guarantee all accesses are within range"
)]
fn segmentize_with_limit(
    lon: &[f64],
    lat: &[f64],
    ele: &[f64],
    segment_velocity: f64,
    max_points: usize,
) -> Result<Vec<Segment>, String> {
    let step = segment_velocity / 36.0;
    if !step.is_finite() || step <= 0.0 {
        return Err("Route velocity must be a positive finite number.".to_owned());
    }
    if lon.len() < 2 || lat.len() < 2 || ele.len() < 2 {
        return Ok(Vec::new());
    }

    // Metres already consumed into the current step at the start of each segment.
    // Carried over from the previous segment so that the 0.1 s cadence is
    // continuous across segment boundaries.
    let mut carry = 0.0_f64;
    let mut total_points = 0usize;

    let mut segments = Vec::with_capacity(lon.len() - 1);

    for i in 0..lon.len() - 1 {
        let start = Point::new(lon[i], lat[i]);
        let end = Point::new(lon[i + 1], lat[i + 1]);
        let avg_elevation = f64::midpoint(ele[i], ele[i + 1]);
        let distance = Geodesic.distance(start, end);

        // Place transmit points at `step - carry`, `2*step - carry`, …
        // i.e. the first point is `step - carry` metres from the segment start.
        let transmit_points: Vec<[f64; 3]> = if distance > 0.0 {
            let mut pts = Vec::new();
            let mut d = step - carry;
            if d <= distance
                && ((distance - d) / step).floor() >= (max_points - total_points) as f64
            {
                return Err(format!(
                    "Route exceeds the limit of {max_points} transmit points; increase the speed or shorten the route."
                ));
            }
            while d <= distance {
                if total_points == max_points {
                    return Err(format!(
                        "Route exceeds the limit of {max_points} transmit points; increase the speed or shorten the route."
                    ));
                }
                let fraction = (d / distance).clamp(0.0, 1.0);
                let pt = Geodesic.point_at_ratio_between(start, end, fraction);
                pts.push([pt.x(), pt.y(), avg_elevation]);
                total_points += 1;
                d += step;
            }
            pts
        } else {
            Vec::new()
        };

        // Update carry: total metres traversed modulo step length.
        carry = (carry + distance) % step;

        segments.push(Segment {
            segment_id: i as i32,
            start_point: start,
            start_elevation: ele[i],
            end_point: end,
            end_elevation: ele[i + 1],
            segment_distance: distance,
            velocity: segment_velocity / 3.6,
            transmit_point_distance: step,
            transmit_points,
        });
    }

    Ok(segments)
}

#[cfg(test)]
mod tests {
    use super::{segmentize, segmentize_with_limit};

    #[test]
    fn fewer_than_two_points_produces_no_segments() {
        assert!(
            segmentize(&[4.0], &[52.0], &[10.0], 36.0)
                .expect("valid speed")
                .is_empty()
        );
    }

    #[test]
    fn transmit_point_spacing_carries_across_short_segments() {
        let lon = [0.0, 0.0000045, 0.000009];
        let lat = [0.0, 0.0, 0.0];
        let ele = [0.0, 10.0, 20.0];

        let segments = segmentize(&lon, &lat, &ele, 36.0).expect("valid speed");

        assert_eq!(segments.len(), 2);
        assert!(
            segments
                .first()
                .expect("first segment")
                .transmit_points
                .is_empty()
        );
        let second = segments.get(1).expect("second segment");
        assert_eq!(second.transmit_points.len(), 1);
        let point = second.transmit_points.first().expect("transmit point");
        assert_eq!(point.get(2).expect("elevation"), &15.0);
    }

    #[test]
    fn segment_metadata_reports_velocity_in_metres_per_second() {
        let segments =
            segmentize(&[0.0, 0.001], &[0.0, 0.0], &[10.0, 20.0], 36.0).expect("valid speed");

        assert_eq!(segments.len(), 1);
        let segment = segments.first().expect("one segment");
        assert_eq!(segment.velocity, 10.0);
        assert_eq!(segment.transmit_point_distance, 1.0);
        assert_eq!(segment.start_elevation, 10.0);
        assert_eq!(segment.end_elevation, 20.0);
    }

    #[test]
    fn invalid_velocity_is_rejected() {
        for velocity in [0.0, -1.0, f64::NAN, f64::INFINITY, f64::MIN_POSITIVE / 1e15] {
            assert!(segmentize(&[0.0, 1.0], &[0.0, 0.0], &[0.0, 0.0], velocity).is_err());
        }
    }

    #[test]
    fn limits_points_across_all_segments_before_allocating() {
        assert!(segmentize(&[0.0, 0.01], &[0.0, 0.0], &[0.0, 0.0], 0.0001).is_err());
        let lon = [0.0, 0.00001, 0.00002];
        let lat = [0.0, 0.0, 0.0];
        let ele = [0.0, 0.0, 0.0];
        assert!(segmentize_with_limit(&lon, &lat, &ele, 36.0, 1).is_err());
        let segments = segmentize_with_limit(&lon, &lat, &ele, 36.0, 2).expect("two points");
        assert_eq!(
            segments
                .iter()
                .map(|s| s.transmit_points.len())
                .sum::<usize>(),
            2
        );
    }
}
