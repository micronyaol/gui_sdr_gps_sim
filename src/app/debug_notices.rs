//! Debug-only triggers that force status-bar notice states at startup, so each
//! state can be checked live without a network failure or a real update.
//!
//! Set `GUI_SDR_GPS_SIM_DEBUG_NOTICES` to a comma-separated list of tokens, e.g.
//! `route-error,import-error,map-error`. Tokens: `location-error`, `rinex-error`,
//! `map-error`, `map-stale`, `route-error`, `import-error`, `update-available`,
//! `update-downloading`, `update-ready`, `update-error`. Release builds ignore the variable.

use super::{MyApp, UiError};
use crate::app::AppStatus;
use crate::updater::{ReadyUpdate, ReleaseInfo, UpdateStatus};

pub(crate) const ENV_VAR: &str = "GUI_SDR_GPS_SIM_DEBUG_NOTICES";

/// Applies the tokens from [`ENV_VAR`], if set. Call after the startup update check
/// has been started, so update tokens can replace its pending result.
pub(crate) fn apply_from_env(app: &mut MyApp) {
    let Ok(spec) = std::env::var(ENV_VAR) else {
        return;
    };
    for token in spec.split(',').map(str::trim).filter(|t| !t.is_empty()) {
        apply_token(app, token);
    }
}

fn apply_token(app: &mut MyApp, token: &str) {
    match token {
        "location-error" => {
            app.location_error = Some(UiError::new("lookup failed", "сбой определения места"));
        }
        "rinex-error" => {
            app.sim_rinex_dl_error = Some(UiError::new("download failed", "сбой загрузки RINEX"));
        }
        "map-error" => {
            app.map_error = Some(UiError::new("download failed", "сбой загрузки карты"));
        }
        "map-stale" => app.map_stale = true,
        "route-error" => {
            app.status =
                AppStatus::Error(UiError::new("missing route name", "нет названия маршрута"));
        }
        "import-error" => {
            app.draw_route_status = Some(UiError::new("invalid GPX file", "неверный GPX-файл"));
        }
        "update-available" => {
            set_update_status(
                app,
                UpdateStatus::Available(ReleaseInfo::for_tests("v9.9.9")),
            );
        }
        "update-downloading" => {
            let release = ReleaseInfo::for_tests("v9.9.9");
            set_update_status(
                app,
                UpdateStatus::Downloading {
                    release,
                    downloaded: 1,
                    total: Some(2),
                },
            );
        }
        "update-ready" => {
            let ready = ReadyUpdate::for_tests(ReleaseInfo::for_tests("v9.9.9"));
            set_update_status(app, UpdateStatus::Ready(ready));
        }
        "update-error" => {
            set_update_status(
                app,
                UpdateStatus::Error("Could not check GitHub Releases".to_owned()),
            );
        }
        unknown => log::warn!("unknown {ENV_VAR} token: {unknown}"),
    }
}

fn set_update_status(app: &mut MyApp, status: UpdateStatus) {
    app.update_state.set_debug_status(status);
}
