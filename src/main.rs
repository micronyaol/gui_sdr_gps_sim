#![warn(clippy::all, rust_2018_idioms)]
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() -> eframe::Result {
    env_logger::init(); // Log to stderr; control with RUST_LOG=debug

    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|arg| arg == "--apply-update") {
        let result = (|| {
            if !matches!(args.len(), 6 | 7) {
                return Err("Invalid update installer arguments.".to_owned());
            }
            let path = |index: usize| {
                args.get(index)
                    .map(std::path::PathBuf::from)
                    .ok_or_else(|| "Missing update installer path.".to_owned())
            };
            let executable = path(2)?;
            let staged_executable = path(3)?;
            let map_argument = args
                .get(4)
                .ok_or_else(|| "Missing update map path.".to_owned())?;
            let map = (map_argument != std::ffi::OsStr::new("-"))
                .then(|| path(4))
                .transpose()?;
            let exit_lock = path(5)?;
            gui_sdr_gps_sim::apply_staged_update(
                &executable,
                &staged_executable,
                map.as_deref(),
                &exit_lock,
            )
        })();
        if let Err(error) = result {
            log::error!("Update installation failed: {error}");
            let language = args.get(6).and_then(|arg| arg.to_str());
            rfd::MessageDialog::new()
                .set_title(gui_sdr_gps_sim::update_install_error_title(language))
                .set_description(&error)
                .set_level(rfd::MessageLevel::Error)
                .show();
        }
        return Ok(());
    }

    if let Some(index) = args.iter().position(|arg| arg == "--download-map") {
        let coordinate = |offset: usize| args.get(index + offset)?.to_str()?.parse::<f64>().ok();
        let center = coordinate(1).zip(coordinate(2));
        return gui_sdr_gps_sim::download_offline_map(center)
            .map_err(|error| eframe::Error::AppCreation(Box::new(std::io::Error::other(error))));
    }

    let native_options = eframe::NativeOptions {
        persistence_path: gui_sdr_gps_sim::prepare_persistence_path()
            .map_err(|error| eframe::Error::AppCreation(Box::new(std::io::Error::other(error))))?,
        viewport: window_viewport(),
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

fn window_viewport() -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_clamp_size_to_monitor_size(true)
        .with_inner_size([1100.0, 750.0])
        .with_min_inner_size([800.0, 600.0])
        .with_maximized(true)
        .with_icon(
            eframe::icon_data::from_png_bytes(&include_bytes!("../assets/img/icon-256.png")[..])
                .expect("Failed to load icon"),
        )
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
    #[test]
    fn window_has_usable_minimum_size() {
        let viewport = super::window_viewport();
        assert_eq!(viewport.min_inner_size, Some(egui::vec2(800.0, 600.0)));
    }

    #[test]
    fn installer_error_title_uses_the_language_passed_by_the_app() {
        assert_eq!(
            gui_sdr_gps_sim::update_install_error_title(Some("ru")),
            "Не удалось установить обновление"
        );
        assert_eq!(
            gui_sdr_gps_sim::update_install_error_title(Some("en")),
            "Update installation failed"
        );
    }
}
