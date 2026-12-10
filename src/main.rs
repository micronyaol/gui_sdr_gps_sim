#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use std::path::{Path, PathBuf};

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr; control with RUST_LOG=debug

    let native_options = eframe::NativeOptions {
        persistence_path: portable_persistence_path(),
        viewport: egui::ViewportBuilder::default()
            .with_clamp_size_to_monitor_size(true)
            .with_inner_size([1100.0, 750.0])
            .with_icon(
                eframe::icon_data::from_png_bytes(
                    &include_bytes!("../assets/img/icon-256.png")[..],
                )
                .expect("Failed to load icon"),
            ),
        ..Default::default()
    };

    eframe::run_native(
        "Gui SDR GPS Sim",
        native_options,
        Box::new(|cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            setup_fonts(&cc.egui_ctx);
            Ok(Box::new(gui_sdr_gps_sim::MyApp::new(cc)))
        }),
    )
}

fn portable_persistence_path() -> Option<PathBuf> {
    let exe_path = std::env::current_exe().ok()?;
    let exe_dir = exe_path.parent()?;
    let persistence_path = portable_settings_path(exe_dir);
    if let Some(path) = &persistence_path {
        log::info!("Portable mode: persisting settings to {}", path.display());
    }
    persistence_path
}

fn portable_settings_path(exe_dir: &Path) -> Option<PathBuf> {
    exe_dir
        .join("portable")
        .is_file()
        .then(|| exe_dir.join("app.ron"))
}

/// Installs a symbol-capable font as a fallback for the proportional family.
///
/// The default egui font subset does not include all Unicode geometric shapes
/// (e.g. ▲ ▼).  This function tries to load a platform system font that does,
/// and appends it to the end of the `Proportional` family so it is only used
/// for glyphs that the primary font cannot render.
fn setup_fonts(ctx: &egui::Context) {
    // Candidate paths, tried in order — first readable file wins.
    let mut candidates: Vec<&str> = Vec::new();

    #[cfg(target_os = "windows")]
    {
        // Segoe UI Symbol has excellent coverage of geometric / misc shapes.
        candidates.push("C:/Windows/Fonts/seguisym.ttf");
        // Fall back to the regular Segoe UI which also covers the basics.
        candidates.push("C:/Windows/Fonts/segoeui.ttf");
    }
    #[cfg(target_os = "macos")]
    {
        candidates.push("/System/Library/Fonts/Supplemental/Symbol.ttf");
        candidates.push("/System/Library/Fonts/Helvetica.ttc");
    }
    #[cfg(target_os = "linux")]
    {
        candidates.push("/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf");
        candidates.push("/usr/share/fonts/TTF/DejaVuSans.ttf");
        candidates.push("/usr/share/fonts/dejavu/DejaVuSans.ttf");
    }

    for path in candidates {
        if let Ok(data) = std::fs::read(path) {
            let mut fonts = egui::FontDefinitions::default();
            fonts.font_data.insert(
                "symbol_fallback".to_owned(),
                egui::FontData::from_owned(data).into(),
            );
            fonts
                .families
                .entry(egui::FontFamily::Proportional)
                .or_default()
                .push("symbol_fallback".to_owned());
            ctx.set_fonts(fonts);
            return;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::portable_settings_path;

    #[test]
    fn portable_marker_uses_app_ron_next_to_executable() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let exe_dir = dir.path();

        assert_eq!(portable_settings_path(exe_dir), None);

        std::fs::write(exe_dir.join("portable"), "").expect("portable marker");
        assert_eq!(
            portable_settings_path(exe_dir),
            Some(exe_dir.join("app.ron"))
        );
    }

    #[test]
    fn portable_marker_must_be_a_file() {
        let dir = tempfile::tempdir().expect("temporary directory");
        let marker_dir = dir.path().join("portable");
        std::fs::create_dir(&marker_dir).expect("marker directory");

        assert_eq!(portable_settings_path(dir.path()), None);
    }
}
