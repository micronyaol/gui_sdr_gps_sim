//! Offline base map.
//!
//! Map tiles are always requested from a tiny loopback server. It answers
//! from the local tile store (`<data root>/map`) and falls back to the online
//! `OpenFreeMap` server for tiles that were never downloaded, so the maps keep
//! working without internet for the downloaded area.

use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock, mpsc};
use std::time::{Duration, SystemTime};

use tokio::io::{AsyncReadExt as _, AsyncWriteExt as _};
use tokio::net::{TcpListener, TcpStream};
use walkers::TileId;
use walkers::sources::{Attribution, OpenFreeMap, TileSource};

/// Whole world is stored up to this zoom.
const WORLD_MAX_ZOOM: u8 = 4;
/// The area around the chosen position is stored up to this zoom.
const REGION_MAX_ZOOM: u8 = 12;
/// Half-size of the stored area in degrees.
const REGION_HALF_SPAN_DEG: f64 = 1.0;
const STAMP_FILE: &str = "complete.stamp";

pub(crate) enum MapDownloadEvent {
    Progress { done: usize, total: usize },
    Finished(Result<(), String>),
}

/// Tile source that points `HttpTiles` at the loopback server.
pub(crate) struct LocalFirstSource {
    port: u16,
}

pub(crate) struct OnlineOpenFreeMap;

impl LocalFirstSource {
    /// Returns `None` when the loopback server could not be started.
    pub(crate) fn new() -> Option<Self> {
        server_port().map(|port| Self { port })
    }
}

impl TileSource for OnlineOpenFreeMap {
    fn tile_url(&self, tile_id: TileId) -> String {
        OpenFreeMap.tile_url(tile_id)
    }

    fn attribution(&self) -> Attribution {
        OpenFreeMap.attribution()
    }

    fn tile_size(&self) -> u32 {
        256
    }

    fn max_zoom(&self) -> u8 {
        OpenFreeMap.max_zoom()
    }
}

impl TileSource for LocalFirstSource {
    fn tile_url(&self, tile_id: TileId) -> String {
        format!(
            "http://127.0.0.1:{}/{}/{}/{}.pbf",
            self.port, tile_id.zoom, tile_id.x, tile_id.y
        )
    }

    fn attribution(&self) -> Attribution {
        OpenFreeMap.attribution()
    }

    fn tile_size(&self) -> u32 {
        256
    }

    fn max_zoom(&self) -> u8 {
        // Deeper levels are over-zoomed from the last downloaded level, so
        // they are not blank when the network is down.
        REGION_MAX_ZOOM
    }
}

pub(crate) fn store_dir() -> Result<PathBuf, String> {
    let dir = crate::paths::data_root()?.join("map");
    std::fs::create_dir_all(&dir)
        .map_err(|error| format!("Cannot create '{}': {error}", dir.display()))?;
    Ok(dir)
}

/// Offline map that ships next to the executable (`<exe dir>/map`).
fn shipped_dir() -> Option<PathBuf> {
    Some(std::env::current_exe().ok()?.parent()?.join("map"))
}

/// Directories searched for tiles: the user's store, then the shipped copy.
fn read_dirs() -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = store_dir().into_iter().collect();
    if let Some(shipped) = shipped_dir()
        && !dirs.contains(&shipped)
    {
        dirs.push(shipped);
    }
    dirs
}

/// When the offline map was last fully downloaded (the newer of the user's
/// store and the shipped copy).
pub(crate) fn downloaded_at() -> Option<SystemTime> {
    read_dirs()
        .iter()
        .filter_map(|dir| {
            std::fs::metadata(dir.join(STAMP_FILE))
                .ok()?
                .modified()
                .ok()
        })
        .max()
}

/// The map is considered out of date after about six months.
const STALE_AFTER: Duration = Duration::from_secs(183 * 24 * 60 * 60);

/// True when an offline map exists but was downloaded over six months ago.
pub(crate) fn is_stale() -> bool {
    downloaded_at()
        .and_then(|time| time.elapsed().ok())
        .is_some_and(|age| age > STALE_AFTER)
}

fn tile_path(dir: &Path, tile: TileId) -> PathBuf {
    dir.join(tile.zoom.to_string())
        .join(tile.x.to_string())
        .join(format!("{}.pbf", tile.y))
}

fn server_port() -> Option<u16> {
    static PORT: OnceLock<Option<u16>> = OnceLock::new();
    *PORT.get_or_init(|| {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0))
            .and_then(|listener| listener.set_nonblocking(true).map(|()| listener))
            .map_err(|error| log::warn!("Offline map server could not start: {error}"))
            .ok()?;
        let port = listener.local_addr().ok()?.port();
        std::thread::Builder::new()
            .name("offline-map-server".into())
            .spawn(move || {
                let Ok(runtime) = tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                else {
                    log::warn!("Offline map server runtime could not start");
                    return;
                };
                runtime.block_on(serve(listener));
            })
            .map_err(|error| log::warn!("Offline map server thread failed: {error}"))
            .ok()?;
        Some(port)
    })
}

#[expect(
    clippy::infinite_loop,
    reason = "the tile server runs for the life of its thread"
)]
async fn serve(listener: std::net::TcpListener) {
    let Ok(listener) = TcpListener::from_std(listener) else {
        return;
    };
    let Ok(client) = reqwest::Client::builder()
        .timeout(Duration::from_secs(10))
        .build()
    else {
        return;
    };
    let dirs = Arc::new(read_dirs());
    loop {
        let Ok((stream, _)) = listener.accept().await else {
            continue;
        };
        tokio::spawn(handle(stream, client.clone(), dirs.clone()));
    }
}

fn parse_request(request: &str) -> Option<TileId> {
    let path = request.lines().next()?.strip_prefix("GET /")?;
    let path = path.split_whitespace().next()?.strip_suffix(".pbf")?;
    let mut parts = path.split('/');
    let zoom = parts.next()?.parse().ok()?;
    let x = parts.next()?.parse().ok()?;
    let y = parts.next()?.parse().ok()?;
    Some(TileId { x, y, zoom })
}

async fn handle(mut stream: TcpStream, client: reqwest::Client, dirs: Arc<Vec<PathBuf>>) {
    let mut buffer = vec![0_u8; 4096];
    let Ok(read) = stream.read(&mut buffer).await else {
        return;
    };
    buffer.truncate(read);
    let body = match parse_request(&String::from_utf8_lossy(&buffer)) {
        Some(tile) => tile_bytes(tile, &client, &dirs).await,
        None => None,
    };
    let header = match &body {
        Some(bytes) => format!(
            "HTTP/1.1 200 OK\r\nContent-Type: application/x-protobuf\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        ),
        None => {
            "HTTP/1.1 404 Not Found\r\nContent-Length: 0\r\nConnection: close\r\n\r\n".to_owned()
        }
    };
    if stream.write_all(header.as_bytes()).await.is_err() {
        return;
    }
    if let Some(bytes) = body
        && stream.write_all(&bytes).await.is_err()
    {
        return;
    }
    if let Err(error) = stream.shutdown().await {
        log::trace!("Offline map connection closed: {error}");
    }
}

async fn tile_bytes(tile: TileId, client: &reqwest::Client, dirs: &[PathBuf]) -> Option<Vec<u8>> {
    for dir in dirs {
        if let Ok(bytes) = tokio::fs::read(tile_path(dir, tile)).await {
            return Some(bytes);
        }
    }
    fetch_online(tile, client).await
}

async fn fetch_online(tile: TileId, client: &reqwest::Client) -> Option<Vec<u8>> {
    let response = client
        .get(upstream_url(client, tile).await)
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?;
    Some(response.bytes().await.ok()?.to_vec())
}

/// URL of a tile on the current `OpenFreeMap` planet build.
///
/// walkers pins an old build, which the server may eventually remove, so the
/// current one is read from the `TileJSON` once per run. A failed lookup falls
/// back to the pinned build and is retried on the next request.
async fn upstream_url(client: &reqwest::Client, tile: TileId) -> String {
    static TEMPLATE: OnceLock<String> = OnceLock::new();
    if TEMPLATE.get().is_none()
        && let Some(template) = current_template(client).await
    {
        TEMPLATE.set(template).ok();
    }
    match TEMPLATE.get() {
        Some(template) => template
            .replace("{z}", &tile.zoom.to_string())
            .replace("{x}", &tile.x.to_string())
            .replace("{y}", &tile.y.to_string()),
        None => OpenFreeMap.tile_url(tile),
    }
}

async fn current_template(client: &reqwest::Client) -> Option<String> {
    #[derive(serde::Deserialize)]
    struct TileJson {
        tiles: Vec<String>,
    }
    let json: TileJson = client
        .get("https://tiles.openfreemap.org/planet")
        .send()
        .await
        .ok()?
        .error_for_status()
        .ok()?
        .json()
        .await
        .ok()?;
    json.tiles.into_iter().next().filter(|t| t.contains("{z}"))
}

fn tile_xy(lat: f64, lon: f64, zoom: u8) -> (u32, u32) {
    let n = f64::from(1_u32 << zoom);
    let lat = lat.clamp(-85.05, 85.05).to_radians();
    let x = (lon + 180.0) / 360.0 * n;
    let y = (1.0 - lat.tan().asinh() / std::f64::consts::PI) / 2.0 * n;
    let max = n - 1.0;
    (
        x.floor().clamp(0.0, max) as u32,
        y.floor().clamp(0.0, max) as u32,
    )
}

/// Tiles of the world overview plus the area around `center` (`lat`, `lon`).
fn tiles_to_download(center: Option<(f64, f64)>) -> Vec<TileId> {
    let mut tiles = Vec::new();
    for zoom in 0..=WORLD_MAX_ZOOM {
        let count = 1_u32 << zoom;
        for x in 0..count {
            for y in 0..count {
                tiles.push(TileId { x, y, zoom });
            }
        }
    }
    if let Some((lat, lon)) = center {
        for zoom in WORLD_MAX_ZOOM + 1..=REGION_MAX_ZOOM {
            let (x0, y1) = tile_xy(lat - REGION_HALF_SPAN_DEG, lon - REGION_HALF_SPAN_DEG, zoom);
            let (x1, y0) = tile_xy(lat + REGION_HALF_SPAN_DEG, lon + REGION_HALF_SPAN_DEG, zoom);
            for x in x0..=x1 {
                for y in y0..=y1 {
                    tiles.push(TileId { x, y, zoom });
                }
            }
        }
    }
    tiles
}

/// Downloads (or, with `refresh`, re-downloads) the offline map on a
/// background thread and reports progress through the returned channel.
/// An `automatic` download quietly does nothing when there is no internet.
pub(crate) fn start_download(
    center: Option<(f64, f64)>,
    refresh: bool,
    automatic: bool,
) -> (
    mpsc::Receiver<MapDownloadEvent>,
    tokio::sync::watch::Sender<bool>,
) {
    let (tx, rx) = mpsc::channel();
    let (cancel_tx, cancel_rx) = tokio::sync::watch::channel(false);
    std::thread::spawn(move || {
        let result = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|error| error.to_string())
            .and_then(|runtime| {
                runtime.block_on(run_or_cancel(
                    cancel_rx,
                    download(center, refresh, automatic, &tx),
                ))
            });
        if tx.send(MapDownloadEvent::Finished(result)).is_err() {
            log::debug!("Offline map download receiver was dropped");
        }
    });
    (rx, cancel_tx)
}

async fn run_or_cancel<F>(
    mut cancel: tokio::sync::watch::Receiver<bool>,
    work: F,
) -> Result<(), String>
where
    F: Future<Output = Result<(), String>>,
{
    tokio::select! {
        biased;
        _ = cancel.changed() => Ok(()),
        result = work => result,
    }
}

/// Downloads the offline map and waits for it; used by the build scripts
/// (`--download-map [LAT LON]`) to prepare the map that ships with a build.
pub(crate) fn download_blocking(center: Option<(f64, f64)>) -> Result<(), String> {
    let (tx, _rx) = mpsc::channel();
    tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|error| error.to_string())?
        .block_on(download(center, false, false, &tx))
}

async fn download(
    center: Option<(f64, f64)>,
    refresh: bool,
    automatic: bool,
    tx: &mpsc::Sender<MapDownloadEvent>,
) -> Result<(), String> {
    let dir = Arc::new(store_dir()?);
    let client = reqwest::Client::builder()
        .timeout(Duration::from_secs(30))
        .user_agent(concat!(
            env!("CARGO_PKG_NAME"),
            "/",
            env!("CARGO_PKG_VERSION")
        ))
        .build()
        .map_err(|error| error.to_string())?;
    if automatic && current_template(&client).await.is_none() {
        log::info!("No internet: automatic offline map download skipped");
        return Ok(());
    }
    let tiles = tiles_to_download(center);
    let total = tiles.len();
    let limit = Arc::new(tokio::sync::Semaphore::new(6));
    let mut tasks = tokio::task::JoinSet::new();
    let (mut done, mut failed) = (0_usize, 0_usize);
    let mut first_error = None;

    let mut collect = |outcome: Result<Result<(), String>, tokio::task::JoinError>,
                       done: &mut usize| {
        *done += 1;
        match outcome {
            Ok(Ok(())) => {}
            Ok(Err(error)) => {
                failed += 1;
                first_error.get_or_insert(error);
            }
            Err(error) => {
                failed += 1;
                first_error.get_or_insert(error.to_string());
            }
        }
        if (*done).is_multiple_of(20) || *done == total {
            // The receiver only disappears when the app is closing.
            tx.send(MapDownloadEvent::Progress { done: *done, total })
                .ok();
        }
    };

    for tile in tiles {
        let Ok(permit) = limit.clone().acquire_owned().await else {
            break;
        };
        while let Some(outcome) = tasks.try_join_next() {
            collect(outcome, &mut done);
        }
        let (client, dir) = (client.clone(), dir.clone());
        tasks.spawn(async move {
            let _permit = permit;
            store_tile(tile, &client, &dir, refresh).await
        });
    }
    while let Some(outcome) = tasks.join_next().await {
        collect(outcome, &mut done);
    }

    if failed > 0 {
        return Err(format!(
            "{failed} of {total} map tiles failed: {}",
            first_error.unwrap_or_default()
        ));
    }
    std::fs::write(dir.join(STAMP_FILE), b"")
        .map_err(|error| format!("Cannot write map stamp: {error}"))
}

async fn store_tile(
    tile: TileId,
    client: &reqwest::Client,
    dir: &Path,
    refresh: bool,
) -> Result<(), String> {
    let path = tile_path(dir, tile);
    if !refresh && tokio::fs::try_exists(&path).await.unwrap_or(false) {
        return Ok(());
    }
    let response = client
        .get(upstream_url(client, tile).await)
        .send()
        .await
        .map_err(|error| error.to_string())?;
    // Empty areas (open ocean) have no tile; they are simply absent offline too.
    if response.status() == reqwest::StatusCode::NOT_FOUND {
        return Ok(());
    }
    let bytes = response
        .error_for_status()
        .map_err(|error| error.to_string())?
        .bytes()
        .await
        .map_err(|error| error.to_string())?;
    if let Some(parent) = path.parent() {
        tokio::fs::create_dir_all(parent)
            .await
            .map_err(|error| error.to_string())?;
    }
    let partial = path.with_extension("part");
    tokio::fs::write(&partial, &bytes)
        .await
        .map_err(|error| error.to_string())?;
    tokio::fs::rename(&partial, &path)
        .await
        .map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{
        LocalFirstSource, OnlineOpenFreeMap, parse_request, run_or_cancel, tile_xy,
        tiles_to_download,
    };
    use walkers::sources::TileSource as _;

    #[tokio::test]
    async fn map_download_stops_when_its_cancel_signal_is_sent() {
        let (cancel, receiver) = tokio::sync::watch::channel(false);
        cancel.send_replace(true);

        assert_eq!(
            run_or_cancel(receiver, std::future::pending()).await,
            Ok(())
        );
    }

    #[test]
    fn parses_tile_requests() {
        let tile = parse_request("GET /7/68/45.pbf HTTP/1.1\r\nHost: x\r\n\r\n").expect("tile");
        assert_eq!((tile.zoom, tile.x, tile.y), (7, 68, 45));
        assert!(parse_request("GET /../secret HTTP/1.1\r\n\r\n").is_none());
    }

    #[test]
    fn region_is_added_around_the_center() {
        assert_eq!(tiles_to_download(None).len(), 341);
        let (x, y) = tile_xy(42.7, 23.3, 12);
        let tiles = tiles_to_download(Some((42.7, 23.3)));
        assert!(tiles.iter().any(|t| t.zoom == 12 && t.x == x && t.y == y));
    }

    #[test]
    fn local_source_keeps_zero_zoom_safe() {
        let source = LocalFirstSource { port: 0 };
        assert_eq!(source.tile_size(), 256);
        assert_eq!(OnlineOpenFreeMap.tile_size(), 256);
    }
}
