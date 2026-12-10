//! Enums describing which page is shown and what background work is running.

use std::borrow::Cow;

/// Interface language; stored independently of the selected page and theme.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub(crate) enum Language {
    #[default]
    English,
    Russian,
}

impl Language {
    pub(crate) const fn text<'a>(self, english: &'a str, russian: &'a str) -> &'a str {
        match self {
            Self::English => english,
            Self::Russian => russian,
        }
    }
}

/// A user-facing error that can be re-rendered after changing languages.
pub struct UiError(Cow<'static, str>, Cow<'static, str>);

impl UiError {
    pub(crate) fn new(
        english: impl Into<Cow<'static, str>>,
        russian: impl Into<Cow<'static, str>>,
    ) -> Self {
        Self(english.into(), russian.into())
    }

    /// Keeps a lower-level diagnostic intact and adds context for Russian readers.
    pub(crate) fn diagnostic(detail: String, russian_context: &str) -> Self {
        let russian = format!("{russian_context}: {detail}");
        Self::new(detail, russian)
    }

    pub(crate) fn text(&self, language: Language) -> &str {
        language.text(&self.0, &self.1)
    }
}

/// Identifies which page is shown in the central panel.
#[derive(Debug, PartialEq, Eq, Clone, Copy, serde::Serialize, serde::Deserialize, Default)]
pub enum AppPage {
    #[default]
    SdrGpsSimulator,
    CreateUmfRoute,
    ManageWaypoints,
    ManageUmfRoutes,
}

/// How the `GeoJSON` route geometry is obtained on the [`AppPage::CreateUmfRoute`] page.
#[derive(Debug, PartialEq, Eq, Clone, Copy, Default)]
pub enum RouteSource {
    /// Fetch the route from the public `BRouter` routing API.
    #[default]
    Brouter,
    /// Load a pre-existing `GeoJSON` file from disk.
    GeoJsonFile,
    /// Draw a polyline on the map.
    DrawImport,
    /// Import a `GPX` or `KML` file and use its track as the route.
    ImportKmlGpx,
}

/// Selects the active tab on the [`AppPage::SdrGpsSimulator`] page.
#[derive(Debug, PartialEq, Eq, Clone, Copy, serde::Serialize, serde::Deserialize, Default)]
pub enum SimTab {
    /// Route-based simulation driven by a user-motion CSV file.
    #[default]
    Dynamic,
    /// Single fixed-position looping simulation (static coordinates).
    Static,
    /// Real-time keyboard-steered receiver position.
    Interactive,
    /// Shared simulation and `HackRF` hardware settings for both simulators.
    Settings,
}

/// Tracks the current state of the background route-generation task.
#[derive(Default)]
pub enum AppStatus {
    #[default]
    Idle,
    Working,
    Done(usize),
    Error(UiError),
}
