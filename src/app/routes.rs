//! Route generation - turning the Create UMF Route form into a transmit-point
//! CSV, via the `BRouter` API, a drawn polyline, or a `GeoJSON` file on disk.

use crate::app::{AppStatus, MyApp, RouteSource, UiError};
use crate::geo::parse_coords;
use crate::route::run_pipeline;

impl MyApp {
    /// Validates the route inputs and spawns the background pipeline task.
    pub fn generate(&mut self) {
        let route_name = self.route_name.trim().to_owned();
        if route_name.is_empty() {
            self.status = AppStatus::Error(UiError::new(
                "Route name must not be empty.",
                "Введите название маршрута.",
            ));
            return;
        }
        if crate::route::validate_route_name(&route_name).is_err() {
            self.status = AppStatus::Error(UiError::new(
                "Route name must be a valid file name without path separators.",
                "Название маршрута должно быть допустимым именем файла без разделителей пути.",
            ));
            return;
        }
        let Ok(velocity) = self.velocity.trim().parse::<f64>() else {
            self.status = AppStatus::Error(UiError::new(
                "Route velocity must be a positive finite number.",
                "Скорость маршрута должна быть положительным конечным числом.",
            ));
            return;
        };
        if !(velocity / 36.0).is_finite() || velocity / 36.0 <= 0.0 {
            self.status = AppStatus::Error(UiError::new(
                "Route velocity must be a positive finite number.",
                "Скорость маршрута должна быть положительным конечным числом.",
            ));
            return;
        }

        match self.route_source {
            RouteSource::Brouter => self.generate_brouter(route_name, velocity),
            RouteSource::GeoJsonFile => self.generate_from_geojson_file(route_name, velocity),
            RouteSource::DrawImport | RouteSource::ImportKmlGpx => {
                self.generate_from_drawn_route(route_name, velocity);
            }
        }
    }

    /// `BRouter` API branch of [`Self::generate`].
    #[expect(
        clippy::indexing_slicing,
        reason = "coords.len() >= 2 guard makes [0]/[1] safe"
    )]
    fn generate_brouter(&mut self, route_name: String, velocity: f64) {
        let mut route_points: Vec<[f64; 2]> = Vec::new();

        match parse_coords(&self.start.text) {
            Ok(coords) if coords.len() >= 2 => route_points.push([coords[1], coords[0]]),
            Ok(_) => {
                self.status = AppStatus::Error(UiError::new(
                    "Start: enter lat, lon",
                    "Начало: введите широту и долготу.",
                ));
                return;
            }
            Err(e) => {
                self.status = AppStatus::Error(UiError::new(
                    format!("Start: {e}"),
                    "Начало: неверный формат координат.",
                ));
                return;
            }
        }

        for (i, via) in self.viapoints.iter().enumerate() {
            match parse_coords(&via.text) {
                Ok(coords) if coords.len() >= 2 => route_points.push([coords[1], coords[0]]),
                Ok(_) => {
                    let point = i + 1;
                    self.status = AppStatus::Error(UiError::new(
                        format!("Via {point}: enter lat, lon"),
                        format!("Точка {point}: введите широту и долготу."),
                    ));
                    return;
                }
                Err(e) => {
                    let point = i + 1;
                    self.status = AppStatus::Error(UiError::new(
                        format!("Via {point}: {e}"),
                        format!("Точка {point}: неверный формат координат."),
                    ));
                    return;
                }
            }
        }

        match parse_coords(&self.end.text) {
            Ok(coords) if coords.len() >= 2 => route_points.push([coords[1], coords[0]]),
            Ok(_) => {
                self.status = AppStatus::Error(UiError::new(
                    "End: enter lat, lon",
                    "Конец: введите широту и долготу.",
                ));
                return;
            }
            Err(e) => {
                self.status = AppStatus::Error(UiError::new(
                    format!("End: {e}"),
                    "Конец: неверный формат координат.",
                ));
                return;
            }
        }

        let profile = self.brouter_profile.clone();
        self.status = AppStatus::Working;
        let tx = self.result_tx.clone();
        self.runtime().spawn(async move {
            let result = run_pipeline(route_points, velocity, route_name, profile).await;
            tx.send(result).ok();
        });
    }

    /// Draw/Import branch of [`Self::generate`].
    ///
    /// Serialises the current `draw_route_points` as a `GeoJSON` `FeatureCollection`,
    /// writes it to `route/drawn_route.geojson`, then runs the segmentation pipeline.
    fn generate_from_drawn_route(&mut self, route_name: String, velocity: f64) {
        if self.draw_route_points.len() < 2 {
            self.status = AppStatus::Error(UiError::new(
                "Draw at least 2 points on the map first.",
                "Добавьте на карту как минимум две точки.",
            ));
            return;
        }

        let coords: Vec<serde_json::Value> = self
            .draw_route_points
            .iter()
            .map(|p| serde_json::json!([p.x(), p.y()]))
            .collect();

        let geojson = match serde_json::to_string_pretty(&serde_json::json!({
            "type": "FeatureCollection",
            "features": [{
                "type": "Feature",
                "geometry": { "type": "LineString", "coordinates": coords },
                "properties": {}
            }]
        })) {
            Ok(s) => s,
            Err(e) => {
                self.status = AppStatus::Error(UiError::new(
                    format!("Failed to serialise route: {e}"),
                    format!("Не удалось сериализовать маршрут: {e}"),
                ));
                return;
            }
        };

        let path = match crate::paths::route_dir() {
            Ok(dir) => dir.join("drawn_route.geojson"),
            Err(e) => {
                self.status = AppStatus::Error(UiError::diagnostic(
                    e,
                    "Не удалось открыть каталог маршрутов",
                ));
                return;
            }
        };

        if let Err(e) = std::fs::write(&path, geojson) {
            self.status = AppStatus::Error(UiError::new(
                format!("Failed to write GeoJSON: {e}"),
                format!("Не удалось записать GeoJSON: {e}"),
            ));
            return;
        }

        self.status = AppStatus::Working;
        let tx = self.result_tx.clone();
        self.runtime().spawn(async move {
            let result = crate::route::run_pipeline_from_geojson(path, velocity, route_name).await;
            tx.send(result).ok();
        });
    }

    /// `GeoJSON`-file branch of [`Self::generate`].
    fn generate_from_geojson_file(&mut self, route_name: String, velocity: f64) {
        let Some(path) = self.route_geojson_path.clone() else {
            self.status = AppStatus::Error(UiError::new(
                "No GeoJSON file selected.",
                "Файл GeoJSON не выбран.",
            ));
            return;
        };
        self.status = AppStatus::Working;
        let tx = self.result_tx.clone();
        self.runtime().spawn(async move {
            let result = crate::route::run_pipeline_from_geojson(path, velocity, route_name).await;
            tx.send(result).ok();
        });
    }
}

#[cfg(test)]
mod tests {
    use super::MyApp;
    use crate::app::{AppStatus, Language, RouteSource};

    fn error_text(app: &MyApp) -> &str {
        let AppStatus::Error(error) = &app.status else {
            panic!("route generation should report an error");
        };
        error.text(Language::English)
    }

    #[test]
    fn generate_rejects_an_empty_route_name() {
        let mut app = MyApp {
            route_name: "  ".to_owned(),
            ..MyApp::default()
        };

        app.generate();

        assert_eq!(error_text(&app), "Route name must not be empty.");
    }

    #[test]
    fn generate_rejects_invalid_velocity_and_names() {
        for velocity in ["0", "-2", "NaN", "50k"] {
            let mut app = MyApp {
                route_name: "route".into(),
                velocity: velocity.into(),
                ..MyApp::default()
            };
            app.generate();
            assert!(error_text(&app).contains("velocity"));
        }
        let mut app = MyApp {
            route_name: r"..\escape".into(),
            ..MyApp::default()
        };
        app.generate();
        assert!(error_text(&app).contains("file name"));
    }

    #[test]
    fn brouter_generation_reports_invalid_start_coordinates() {
        let mut app = MyApp {
            route_name: "test".to_owned(),
            start: crate::waypoint::WaypointEntry {
                text: "not coordinates".to_owned(),
            },
            ..MyApp::default()
        };

        app.generate();

        assert!(error_text(&app).starts_with("Start:"));
    }

    #[test]
    fn brouter_generation_identifies_invalid_via_points() {
        let mut app = MyApp {
            route_name: "test".to_owned(),
            start: crate::waypoint::WaypointEntry {
                text: "52.0, 4.0".to_owned(),
            },
            viapoints: vec![crate::waypoint::WaypointEntry {
                text: "invalid".to_owned(),
            }],
            ..MyApp::default()
        };

        app.generate();

        assert!(error_text(&app).starts_with("Via 1:"));
    }

    #[test]
    fn geojson_generation_requires_a_selected_file() {
        let mut app = MyApp {
            route_name: "test".to_owned(),
            route_source: RouteSource::GeoJsonFile,
            ..MyApp::default()
        };

        app.generate();

        assert_eq!(error_text(&app), "No GeoJSON file selected.");
    }

    #[test]
    fn drawn_route_generation_requires_two_points() {
        let mut app = MyApp {
            route_name: "test".to_owned(),
            route_source: RouteSource::DrawImport,
            ..MyApp::default()
        };

        app.generate();

        assert_eq!(error_text(&app), "Draw at least 2 points on the map first.");
    }
}
