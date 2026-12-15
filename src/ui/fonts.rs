use egui::{Context, FontData, FontDefinitions, FontFamily};
use epaint_default_fonts::{HACK_REGULAR, UBUNTU_LIGHT};

fn bundled_fonts() -> FontDefinitions {
    let mut fonts = FontDefinitions::empty();
    fonts.font_data.insert(
        "Ubuntu Light".to_owned(),
        FontData::from_static(UBUNTU_LIGHT).into(),
    );
    fonts.font_data.insert(
        "Hack".to_owned(),
        FontData::from_static(HACK_REGULAR).into(),
    );
    fonts.families.insert(
        FontFamily::Proportional,
        vec!["Ubuntu Light".to_owned(), "Hack".to_owned()],
    );
    fonts.families.insert(
        FontFamily::Monospace,
        vec!["Hack".to_owned(), "Ubuntu Light".to_owned()],
    );
    fonts
}

pub(crate) fn install_fonts(ctx: &Context) {
    let mut fonts = bundled_fonts();
    #[cfg(target_os = "windows")]
    let candidates = [
        "C:/Windows/Fonts/seguisym.ttf",
        "C:/Windows/Fonts/segoeui.ttf",
    ];
    #[cfg(target_os = "macos")]
    let candidates = [
        "/System/Library/Fonts/Supplemental/Symbol.ttf",
        "/System/Library/Fonts/Helvetica.ttc",
    ];
    #[cfg(target_os = "linux")]
    let candidates = [
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
    ];
    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let candidates: [&str; 0] = [];

    for path in candidates {
        if let Ok(data) = std::fs::read(path) {
            fonts.font_data.insert(
                "symbol_fallback".to_owned(),
                FontData::from_owned(data).into(),
            );
            fonts
                .families
                .entry(FontFamily::Proportional)
                .or_default()
                .push("symbol_fallback".to_owned());
            break;
        }
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
pub(crate) fn test_context() -> Context {
    let ctx = Context::default();
    ctx.set_fonts(bundled_fonts());
    ctx
}

#[cfg(test)]
pub(crate) fn run_test_ui(
    ctx: &Context,
    input: egui::RawInput,
    draw: impl FnMut(&mut egui::Ui),
) -> egui::FullOutput {
    let mut output = ctx.run_ui(input, draw);
    output.textures_delta.clear();
    output
}
