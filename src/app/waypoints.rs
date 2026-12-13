//! Waypoint persistence and the add / edit / delete operations behind the
//! Manage Waypoints page.

use std::path::PathBuf;

use crate::app::MyApp;

impl MyApp {
    /// Reloads waypoints from `waypoint/waypoint.json` into `self.waypoints`.
    pub fn load_waypoints(&mut self) {
        let path = crate::paths::waypoint_dir()
            .map(|d| d.join("waypoint.json"))
            .unwrap_or_else(|e| {
                log::warn!("Could not create waypoint directory: {e}");
                PathBuf::from("waypoint.json")
            });
        self.waypoints = crate::waypoint::load_waypoints(&path);
        self.waypoints_loaded = true;
    }

    /// Persists `self.waypoints` to `waypoint/waypoint.json`.
    pub fn save_waypoints(&self) {
        let path = crate::paths::waypoint_dir()
            .map(|d| d.join("waypoint.json"))
            .unwrap_or_else(|e| {
                log::warn!("Could not create waypoint directory: {e}");
                PathBuf::from("waypoint.json")
            });
        crate::waypoint::save_waypoints(&path, &self.waypoints);
    }

    /// Copies the waypoint at `index` into the edit form.
    /// Calling again with the same index cancels the edit.
    #[expect(
        clippy::indexing_slicing,
        reason = "index comes from .position(), always valid"
    )]
    pub fn edit_waypoint(&mut self, index: usize) {
        if self.editing_index == Some(index) {
            self.editing_index = None;
            return;
        }
        self.editing_index = Some(index);
        self.new_waypoint = self.waypoints[index].clone();
        self.new_waypoint_coords = format!(
            "{}, {}",
            self.waypoints[index].lat, self.waypoints[index].lon
        );
        self.new_waypoint_coord_error = None;
    }

    /// Removes the waypoint at `index`.
    pub fn delete_waypoint(&mut self, index: usize) {
        self.waypoints.remove(index);
    }
}

#[cfg(test)]
mod tests {
    use super::MyApp;
    use crate::waypoint::Waypoint;

    #[test]
    fn editing_a_waypoint_copies_its_values_into_the_form() {
        let mut app = MyApp::default();
        app.waypoints.push(Waypoint {
            lat: 52.1,
            lon: 4.3,
            name: "Home".to_owned(),
            location: "Amsterdam".to_owned(),
            category: "Personal".to_owned(),
        });

        app.edit_waypoint(0);

        assert_eq!(app.editing_index, Some(0));
        assert_eq!(app.new_waypoint.name, "Home");
        assert_eq!(app.new_waypoint_coords, "52.1, 4.3");
        assert!(app.new_waypoint_coord_error.is_none());
    }

    #[test]
    fn editing_the_same_waypoint_again_cancels_the_edit() {
        let mut app = MyApp::default();
        app.waypoints.push(Waypoint::default());
        app.edit_waypoint(0);

        app.edit_waypoint(0);

        assert!(app.editing_index.is_none());
    }

    #[test]
    fn deleting_a_waypoint_removes_only_that_entry() {
        let mut app = MyApp {
            waypoints: vec![
                Waypoint {
                    name: "First".to_owned(),
                    ..Waypoint::default()
                },
                Waypoint {
                    name: "Second".to_owned(),
                    ..Waypoint::default()
                },
            ],
            ..MyApp::default()
        };

        app.delete_waypoint(0);

        assert_eq!(app.waypoints.len(), 1);
        assert_eq!(
            app.waypoints.first().expect("remaining waypoint").name,
            "Second"
        );
    }
}
