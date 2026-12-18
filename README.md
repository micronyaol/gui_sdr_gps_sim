# GUI SDR GPS Simulator

A cross-platform desktop application for **generating and transmitting realistic GNSS signals** via a HackRF One software-defined radio. It supports **GPS L1 C/A** and **Galileo E1** — both share the 1575.42 MHz carrier and are combined into a single IQ stream. It includes a full route creation toolset so you can simulate a receiver moving along any path in the world — a city walk, a car journey, a flight — and feed that signal to real GNSS hardware.

This repository is a fork of [okiedocus/gui_sdr_gps_sim](https://github.com/okiedocus/gui_sdr_gps_sim), which was based on and inspired by [osqzss/gps-sdr-sim](https://github.com/osqzss/gps-sdr-sim) and [Mictronics/multi-sdr-gps-sim](https://github.com/Mictronics/multi-sdr-gps-sim).

The Galileo E1 signal-generation core (CBOC, GGTO, I/NAV and Galileo RINEX handling) is a Rust port of the Galileo functionality in `gpssim.c` from [shad0w82/gnss-sdr-sim](https://github.com/shad0w82/gnss-sdr-sim). The E1-B/E1-C primary-code tables follow Galileo OS SIS ICD Annex C.7 and were transcribed from the MIT-licensed `gal-osnma-sim` project's `include/PRN_CODE.h`.

Built in Rust using [egui](https://github.com/emilk/egui) / [eframe](https://github.com/emilk/egui). Runs natively on **Windows, Linux, and macOS**.
See [CHANGELOG.md](CHANGELOG.md) for the release history and detailed fixes.

> **Legal notice:** Transmitting GPS signals without authorisation is regulated or prohibited in most jurisdictions and can interfere with safety-critical systems. Only use this software in a properly shielded enclosure or with the appropriate regulatory licences. The authors accept no liability for misuse.

---

## Why this project exists

GPS simulation is useful for testing navigation hardware and software without needing to go outside, but professional GPS simulators cost thousands of euros. This project aims to provide a free, open-source alternative that runs on affordable SDR hardware (a HackRF One costs around €300) and is accessible to hobbyists, researchers, and developers.

The goal is a polished, easy-to-use desktop application — not just a command-line tool — so that people who are not RF engineers can use it too.

---

## Table of contents

1. [Features at a glance](#features-at-a-glance)
2. [Hardware requirements](#hardware-requirements)
3. [Software requirements](#software-requirements)
4. [Installation](#installation)
5. [Where files are stored](#where-files-are-stored)
6. [Quick start](#quick-start)
7. [GPS Simulator](#gps-simulator)
   - [Dynamic mode](#dynamic-mode)
   - [Static mode](#static-mode)
   - [Interactive mode](#interactive-mode)
   - [Simulator settings](#simulator-settings)
   - [RINEX updates](#rinex-updates)
   - [Constellations](#constellations)
   - [SDR output options](#sdr-output-options)
8. [Create Route](#create-route)
   - [BRouter API](#brouter-api)
   - [GeoJSON file](#geojson-file)
   - [Draw on map](#draw-on-map)
   - [GPX / KML import](#gpx--kml-import)
9. [Manage Waypoints](#manage-waypoints)
10. [Route Library](#route-library)
11. [Verifying a capture](#verifying-a-capture)
12. [GNU Radio flow graphs](#gnu-radio-flow-graphs)
13. [File layout](#file-layout)
14. [Building from source](#building-from-source)
15. [Contributing](#contributing)
16. [License](#license)

---

## Features at a glance

| Feature | Description |
|---|---|
| **GNSS simulation** | Generate GPS L1 C/A and Galileo E1 signals using RINEX navigation data. |
| **Simulation modes** | Follow a saved route, hold a fixed position, or steer interactively. |
| **Output options** | Supports HackRF One, IQ and PortaPack files, and UDP/TCP streaming. |
| **Route creation** | Build routes with BRouter, draw them on the map, or import GPX, KML, or GeoJSON files. |
| **Route and waypoint management** | Preview and edit saved routes, and save named waypoints for reuse. |
| **Maps and satellite view** | Follow route playback on the map, download maps for offline use, and see visible satellites on a sky plot. |

---

## Hardware requirements

| Item | Details |
|---|---|
| **HackRF One** | Required for RF transmission. [Great Scott Gadgets](https://greatscottgadgets.com/hackrf/) or compatible clone. |
| GPS receiver | Any device you want to test — u-blox modules, handheld GPS units, smartphones (in a shielded enclosure) |
| RF attenuator + cable | Recommended for direct connection between HackRF and GPS receiver (30–40 dB attenuation typical) |
| Shielded enclosure | Required for safe, legal use — prevents the signal leaking outside your test setup |

The HackRF driver must be accessible without administrator / root privileges:

- **Windows:** replace the HackRF USB driver with WinUSB using [Zadig](https://zadig.akeo.ie/)
- **Linux:** install a udev rule — see [HackRF documentation](https://hackrf.readthedocs.io/en/latest/getting_started_hackrf_gnuradio.html)
- **macOS:** no extra steps needed

---

## Software requirements

| Requirement | Notes |
|---|---|
| **WGPU-compatible graphics driver** | Required for the desktop interface and OpenFreeMap vector tiles. WGPU can use Direct3D 12 on Windows, Vulkan on Linux, and Metal on macOS. The app does not use the previous OpenGL renderer. |
| **Internet connection** | Needed for online routing, RINEX downloads, map downloads, and the optional first-run approximate-location lookup. Route generation through BRouter requires no API key. |

---

## Installation

### Pre-built binaries (recommended)

Download the latest release for your platform from the [Releases page](https://github.com/micronyaol/gui_sdr_gps_sim/releases):

| Platform | File |
|---|---|
| Windows (x86_64) | `gui_sdr_gps_sim-windows-x86_64.zip` |
| Linux (x86_64) | `gui_sdr_gps_sim-linux-x86_64.tar.gz` |
| macOS (Apple Silicon) | `gui_sdr_gps_sim-macos-aarch64.tar.gz` |
| macOS (Intel) | `gui_sdr_gps_sim-macos-x86_64.tar.gz` |

Extract the release archive (ZIP on Windows, TAR.GZ on Linux and macOS) and run
the binary. No installer is required. Release archives include
the global offline map overview when available; regional detail is downloaded
separately.

The app checks for stable releases at startup. Use the update notice in the
status bar or open **GPS Simulator → Settings → Application Settings**. Select
**Download update**, then **Restart to install** once no simulation is running.
The app verifies the download against the release's SHA-256 digest and replaces
the executable and any bundled map files without removing your settings, routes,
waypoints, or downloaded data. The executable folder must be writable.

If an older Windows release reports an invalid executable path during an
update, close the app and manually replace the executable with the one from
the release ZIP, keeping your existing data files.

**Linux:** install the required system libraries before running:
```bash
sudo apt-get install -y \
  libxcb-render0-dev libxcb-shape0-dev libxcb-xfixes0-dev \
  libxkbcommon-dev libssl-dev libudev-dev libgtk-3-dev
```

### Build from source

Install [rustup](https://rustup.rs/). It selects Rust 1.95 automatically from the
[repository's toolchain file](./rust-toolchain).

```bash
git clone https://github.com/micronyaol/gui_sdr_gps_sim
cd gui_sdr_gps_sim
cargo run --release
```

The app uses WGPU because the current `walkers` vector-tile renderer requires it.

---

## Where files are stored

Routes, waypoints and downloaded RINEX files live in three folders — `route/`,
`waypoint/` and `rinex/` — under a single **data directory**.

**Offline base map:** Maps are stored in `map/` in the data directory. When
offline tiles are unavailable, the app uses OpenFreeMap online.

The bundled overview covers the world at zoom levels 0–4. Download regional
detail for the current map area using **GPS Simulator → Settings → Application
Settings → Offline base map**. Progress and stale-map notices appear in the
status bar; maps are flagged as stale after about six months.

To download maps without opening the app, run
`gui_sdr_gps_sim --download-map [LAT LON]`.

The app
picks the first of these it can actually write to, and logs the choice at
start-up (`RUST_LOG=info`):

| Order | Location | Typical case |
|---|---|---|
| 1 | `$GUI_SDR_GPS_SIM_DATA_DIR` | Set it yourself to pin the location |
| 2 | The current working directory | Launched from a terminal, or `cargo run` from the source tree |
| 3 | The folder holding the executable | Double-clicked from the folder you extracted the release into |
| 4 | The per-user data folder | Everything else — see below |

The per-user fallback is `%APPDATA%\Gui SDR GPS Sim\data` on Windows,
`~/.local/share/guisdrgpssim` on Linux and
`~/Library/Application Support/Gui-SDR-GPS-Sim` on macOS. Every *Browse* dialog
opens in the right folder regardless of which one was chosen.

By default, **Portable mode** stores application settings in `app.ron` next to
the executable. If that file does not exist, existing per-user settings are
copied there on first launch. Under **GPS Simulator → Settings → Application
Settings**, disable portable mode to use the per-user settings directory instead.
Changing the option copies current settings to the selected location, which is
loaded on the next launch.
Route, waypoint, and RINEX data continue to use the data-directory rules above.

The working directory is skipped when it is a filesystem root or sits under the
Windows directory: a Start-menu shortcut with no working directory set starts the
process in `C:\Windows\system32`, which is why earlier versions reported
*"Cannot create 'C:\Windows\system32\rinex': Access denied (os error 5)"*.

---

## Quick start

1. Open **GPS Simulator → Settings**. Under **RINEX Navigation Data**, select a
   local file, or use **RINEX Updates → Download latest file**. See [RINEX
   updates](#rinex-updates) for the available formats and freshness checks.
2. Under **Output Sink**, choose **IQ File** to save a capture or **Null** to
   try the simulator without hardware. **HackRF** is the default output; in the
   current development build it starts transmitting without a confirmation dialog.
   Use RF output only in an authorized, shielded setup.
3. Choose a mode. In **Dynamic Mode**, select a saved route or create one under
   **Create Route**. In **Static Mode** or **Interactive Mode**, set a position
   instead.
4. Click the mode's **Start** button in the header. Check progress on the map
   and the selected output in the status bar. Click **Stop** to end the run.

On map pages, drag the vertical divider to resize the map and controls. Use the
mouse wheel or the zoom buttons to zoom. On first launch the map opens at world
zoom while `ipwho.is` looks up an approximate map centre using your IP address.
The lookup does not change simulation coordinates.

Use the sidebar to select a **System**, **Light**, or **Dark** theme, switch
between English and Russian (**EN/RU**), or open **About** for the version,
release notes, and issue tracker. The app remembers the interface language,
last page, and simulator tab.

---

## GPS Simulator

The **GPS Simulator** page has four tabs: **Dynamic Mode**, **Static Mode**,
**Interactive Mode**, and **Settings**. The header has a start button for the
active mode and a shared **Stop** button.

### Dynamic mode

Simulates a receiver moving along a route loaded from a CSV file.

**Steps:**

1. Select the [RINEX navigation file](#rinex-updates) shared by all modes.
2. **Select a route** — either:
   - Click a row in the **Route Library** table to auto-fill the path and preview the route on the map, or
   - Click *Browse* next to *Route CSV* to select a compatible `.csv` file manually.

3. Click **Start Dynamic**. The live map shows the simulated position moving along the route. The progress bar and output counter update during playback.

4. Click **Stop** at any time to halt the simulation cleanly.

**What you see while running:**
- Position marker on the map, updated every frame
- Progress bar (percentage through the route)
- Cumulative bytes sent to the output sink
- Satellite sky plot showing azimuth / elevation of all visible SVs, updated once per second

---

### Static mode

Holds a fixed geographic coordinate. Useful for testing that a device can get a fix at a specific known location.

Latitude must be within ±90°, longitude within ±180°, and altitude finite.

**Steps:**

1. Select the RINEX navigation file.
2. Enter **Latitude** and **Longitude** in decimal degrees or select a saved
   waypoint. Enter **Altitude** in metres above the WGS-84 ellipsoid.
3. Set **Loop duration** (default: **900 s**). Static Mode repeats until stopped.
4. Click **Start Static**.

---

### Interactive mode

Move the simulated receiver position in real time while the simulation is running. Useful for live demonstrations or manual testing.

The starting position has the same coordinate limits as [Static mode](#static-mode).

**Steps:**

1. Select the RINEX navigation file.
2. Set a starting **Latitude**, **Longitude**, and **Altitude**.
3. Click **Start Interactive**. Adjust **Bearing**, **Speed**, and **Vertical
   speed** using the on-screen controls or the `A`/`D`, `E`/`Q`, and `W`/`S`
   keys, respectively.
4. Use **Stop all motion** to zero both speeds without ending the simulation,
   or **Stop** in the header to end it.

---

### Simulator settings

The **Settings** tab applies to all three modes. Simulation settings are saved
between sessions and locked during simulation or RINEX analysis.

#### RINEX updates

Use **RINEX Navigation Data → Select file…** to choose a local file, or
**RINEX Updates → Download latest file** to download one into `rinex/` in the
[data directory](#where-files-are-stored). **Source format** controls downloads
only; it does not change the file already selected.

- **RINEX 2 GPS** contains GPS navigation data. **RINEX 3 multi-GNSS** is the
  default download format and can include both GPS and Galileo.
- **Sources…** lists the servers for each format, including the hourly
  [GitHub mirror](https://github.com/micronyaol/gui_sdr_gps_sim/tree/rinex-data).
  For each UTC day, the app queries the sources concurrently and uses the first
  valid file. It checks today and up to seven earlier days.
- **Update automatically** is enabled by default for new settings. While
  idle, the app checks at startup and every five minutes for a missing file or
  median GPS ephemeris age over two hours. It waits at least 15 minutes after
  a failed download, or 60 minutes if a successful download is still stale.

#### SDR output

When **HackRF** is selected under **Output Sink**, **HackRF Settings** shows USB
status, firmware, and driver or permission guidance. Use **Rescan** to check
again. Depending on the detected mode, the app offers **Switch to HackRF mode**
or separate **Reset HackRF** and **Switch to PortaPack** actions. None of these
actions starts transmission, and reconnecting a device does not resume output.

| Setting | Description |
|---|---|
| **Output Sink** | Where to send the IQ samples — see [SDR output options](#sdr-output-options) below |
| **Sample rate** | Applies to all outputs. **Auto** selects 3 MSPS for GPS-only or 5 MSPS with Galileo; manual rates range from 1.25 to 20 MSPS in 50 kHz steps. Use 15 MSPS for the full Galileo CBOC waveform; below 14.322 MSPS, its BOC(6,1) component is omitted. Below 2.046 MSPS, GPS L1 C/A aliases. HackRF and PortaPack share this control. |
| **TX VGA Gain (dB)** | HackRF baseband TX gain, 0–47 dB. Defaults to 47 dB. Over the air a receiver typically needs most of that range; turn it down for a direct cable connection, where 47 dB will overdrive the receiver. |
| **RF Amplifier** | Enables the HackRF built-in +11 dB RF amplifier. Use only when needed and in a shielded setup — it can overdrive a directly connected receiver. |

#### Signal timing

| Setting | Description |
|---|---|
| **Start time** | Defaults to `now`, using the current UTC clock. `YYYY/MM/DD,hh:mm:ss` sets a specific UTC time. Clear the field to use the first epoch in the RINEX file. |
| **Overwrite TOC/TOE** | Forces all ephemeris clock and orbit epochs to match the configured start time. Useful when using older RINEX files. |

#### RF parameters

| Setting | Description |
|---|---|
| **Centre frequency (Hz)** | HackRF carrier frequency. Default is GPS L1 C/A = 1 575 420 000 Hz. |
| **Baseband filter** | **Auto** displays the supported HackRF filter bandwidth selected from the sample rate. Clear **Auto** to select a bandwidth manually. |

#### Constellations

| Setting | Description |
|---|---|
| **GPS L1 C/A** | Always enabled. 1023-chip Gold code at 1.023 Mcps, up to 32 satellites (PRN 1–32). |
| **Galileo E1-B** | Optional. E1-B/E1-C memory codes (Galileo PRNs 1–36) at 1.023 Mcps with the CBOC(6,1,1/11) waveform and an I/NAV message (almanac, GST-UTC, GGTO, ionosphere). Requires a RINEX 3 nav file with Galileo (`E`) records. |

Selecting or downloading a RINEX file automatically enables the optional constellations with ephemeris data in that file. You can change those selections afterwards; they are remembered until another file is selected.

The simulator tracks up to 24 channels across enabled constellations.

#### Signal modelling

| Setting | Description |
|---|---|
| **Disable ionospheric model** | Skips the Klobuchar ionospheric delay model. Useful for spacecraft scenarios above the ionosphere. |
| **Tropospheric delay** | Enables or disables the Saastamoinen tropospheric delay model. |
| **Fixed gain** | Holds all satellite signals at a constant level instead of computing free-space path loss per satellite. |
| **Elevation mask (°)** | Satellites below this elevation angle are excluded. 0 = no mask (all satellites used). |
| **Block PRNs** | Comma-separated list of PRN numbers to exclude (applies to all constellations). |
| **Oscillator offset (ppb)** | Simulate a receiver clock frequency offset in parts-per-billion. |
| **Leap seconds** | Manual override for leap second correction: GPS week, day of week (1–7), delta leap seconds. |

#### Logging

| Setting | Description |
|---|---|
| **Position log** | Write a CSV log of the simulated receiver position to the specified file path. |

---

### SDR output options

| Output | Description |
|---|---|
| **HackRF** (default) | Output via a connected HackRF One. Current development builds begin RF output on the mode's **Start** action without a separate confirmation; older releases may prompt first. |
| **IQ File** | Write raw signed 8-bit interleaved IQ samples to a binary file (`[I0, Q0, I1, Q1, …]`). |
| **PortaPack C8** | Write a `.C8` file for the Mayhem GPS Sim app and a matching `.TXT` file containing the GPS L1 centre frequency and selected sample rate. Uses the same Auto/manual sample-rate setting as HackRF; 2.6 MHz can be selected manually for PortaPack compatibility. Copy both files into the SD card's `GPS/` folder. Galileo at 2.6 MSPS has a truncated spectrum; use GPS-only for full-band PortaPack playback. |
| **UDP stream** | Stream IQ bytes to a UDP destination (e.g. `127.0.0.1:4567`). Packets are 32 768 bytes. |
| **TCP server** | Open a TCP server on the specified port. The app waits for a client, then streams IQ bytes continuously. |
| **Null** | Generate the signal but discard all output. Useful for benchmarking or testing without hardware. |

While a simulation is running, the left side of the bottom status bar shows the selected output sink, its destination or RF settings, sample rate, and cumulative output data.

The status bar shows at most one notice per side, prioritizing errors and
in-progress work. RINEX, offline-map, and app-update notices appear on the
right; errors and simulation output status appear on the left. Hover over
truncated text to read it in full, or click **+N more** to see all notices.
An available app update can be dismissed until a newer version is published.

> The UDP and TCP outputs work with the included [GNU Radio flow graphs](#gnu-radio-flow-graphs).
>
---

## Create Route

A **route CSV** is a motion file with one simulated receiver position every 100 ms. Each row contains the time in seconds followed by the Earth-centered, Earth-fixed (ECEF) X, Y, and Z coordinates in meters.

Navigate to **Create Route** using the left sidebar.

**Before generating:**
1. Enter a **Route name** — becomes the filename (`{name}.csv` and `{name}.geojson`); it must not contain path separators.
2. Enter a **Velocity (km/h)** — a positive finite speed at which the receiver moves along the route.
3. Choose one of the four route sources below, then click **Generate Route CSV**.

Routes are limited to 5,000,000 transmit points. If the limit is exceeded,
increase the speed or shorten the route.

The route is saved to `route/` in the [data directory](#where-files-are-stored)
and appears immediately in the Route Library.

---

### BRouter API

Fetches a walking, cycling, or driving route between waypoints using the public [BRouter](https://brouter.de/brouter-web/) service. This requires an internet connection but no account or API key. BRouter is elevation-aware; route profiles include walking/hiking, cycling, and car options.

**Steps:**
1. Choose a **profile**: walking/hiking, cycling, low-traffic cycling, or driving.
2. Enter **Start** coordinates (`lat, lon`). Click the field label to pick from your saved Waypoints.
3. Optionally add one or more **Via** points.
4. Enter **End** coordinates.
5. The map shows coloured markers as you type — green (start), orange (via), red (end).
6. Click **Generate Route CSV**.

The app calls the public BRouter API, receives a 3D GeoJSON route, converts it to 100 ms transmit points at the configured velocity, and saves the CSV. Public-service availability and acceptable usage are subject to BRouter's service policies.

---

### GeoJSON file

Load a pre-existing route from a `.geojson` or `.json` file containing a `LineString` or `MultiLineString` geometry.

**Steps:**
1. Select **Load GeoJSON file** as the source.
2. Click *Browse* and open the file.
3. The route appears on the map.
4. Click **Generate Route CSV**.

---

### Draw on map

Draw a route interactively by clicking directly on the map.

| Action | Result |
|---|---|
| Click on empty map area | Append a new endpoint at the end of the route |
| Click near an existing segment | Insert a new vertex at that point along the segment |
| Drag an existing vertex | Move it to a new position |
| **Undo** button | Remove the last added point |
| **Clear** button | Remove all points and start over |
| *Browse* (import) | Load a GPX or KML file as the starting shape, then continue editing |

Click **Generate Route CSV** when the route is ready.

---

### GPX / KML import

Import a track recorded by a GPS device or exported from a mapping application.

**Steps:**
1. Select **Import KML / GPX** as the source.
2. Click *Browse* and open a `.gpx` or `.kml` file.
3. The track appears on the map.
4. Click **Generate Route CSV**.

---

## Manage Waypoints

Navigate to **Manage Waypoints** using the left sidebar.

Waypoints are named geographic coordinates that can be quickly selected as the start, via, or end point when creating routes — saving you from typing coordinates repeatedly.

| Action | How |
|---|---|
| **Add** | Enter a name, location, category, and coordinates (`lat, lon`), then click **Add Waypoint** |
| **Pick from map** | Click a location on the map to fill coordinates automatically |
| **Edit** | Click *Edit* on any row to re-open the form with existing values |
| **Delete** | Click *Delete* on any row |
| **Filter** | Type in the search box to filter by name, location, or category |
| **Sort** | Click any column header; click again to reverse |

Waypoints are saved to the `waypoint/` folder of the [data directory](#where-files-are-stored) and persist across sessions.

---

## Route Library

Navigate to **Route Library** using the left sidebar.

Shows route CSV files in the [data directory](#where-files-are-stored) with their
distance, estimated duration, and velocity.

| Action | How |
|---|---|
| **Preview** | Click any row to show the route geometry on the map |
| **Edit** | Click *Edit* to open the interactive route editor |
| **Delete** | Click *Delete* to remove the `.csv` and `.geojson` files |

**Interactive route editor:**
- Drag any vertex to move it.
- Click near a segment to insert a point there.
- Click away from all segments to append a new endpoint.
- Click **Done** to return to the library.
- Click **Open in Draw Route** to transfer the geometry to the *Create Route → Draw route* editor, with name and velocity pre-filled.

---

## Verifying a capture

Recording an IQ file and looking at its spectrum tells you the signal is
*present*. It cannot tell you whether a receiver will get a **fix** — everything
that decides position lives in the 50 bps navigation data and in the
code-phase-to-pseudorange relationship, and none of it is visible to a spectrum
plot or an acquisition search.

`gnuradio/gps_nav_decode.py` is a complete software receiver that runs the whole
path over a capture and reports the answer as a position:

```bash
# generate a capture (Settings → Output Sink → IQ File), then:
python gnuradio/gps_nav_decode.py --file capture.iq --truth 52.3791 4.9003 5.0
```

It needs at least ~35 s of capture. Three lines carry most of the diagnosis:

| Line | What it means |
|---|---|
| `Tracking N satellites` (from the app) | a low count means ephemeris selection found little usable data — get a fresher RINEX |
| `subframe t_tx` | must equal the GPS time the app printed at start-up; a shortfall of a multiple of 30 s means the navigation frame lags the signal |
| `residual rms` | tens of metres is correct — no ionospheric or tropospheric correction is applied here. Kilometres mean the pseudoranges and the broadcast ephemeris disagree |

For a HackRF-to-HackRF capture add `--dopp-max 40000`: two radios run from
independent crystals, which differ by tens of kHz at L1.

---

## GNU Radio flow graphs

The `gnuradio/` folder contains ready-to-use GNU Radio flow graphs for working with the app's network output.

### `gps_udp_to_hackrf_simple` — UDP → HackRF

The simplest bridge: receives the app's UDP IQ stream and retransmits it directly via HackRF. No visualisation.

```
App (UDP output) → network_udp_source → interleaved_char_to_complex → osmosdr_sink (HackRF)
```

Set the app output to **UDP** → `127.0.0.1:4567`. Start the GNU Radio script first, then start the simulation.

```bash
python gnuradio/gps_udp_to_hackrf_simple.py
```

---

### `gps_network_to_hackrf` — Network stream → Visualise → HackRF

Full-featured: receives the IQ stream (UDP or TCP), shows live FFT spectrum, waterfall, time domain, and constellation, and simultaneously retransmits via HackRF.

```
App (TCP or UDP)
    │
    ├──► FFT spectrum (Tab 0)
    ├──► Waterfall (Tab 1)
    ├──► Time domain (Tab 2)
    ├──► Constellation (Tab 3)
    └──► HackRF TX @ 1575.42 MHz
```

TCP is recommended — no packet loss, no datagram alignment issues. Set the app output to **TCP**, start the simulation first (the app is the server), then start the GNU Radio script.

```bash
python gnuradio/gps_network_to_hackrf.py
```

---

### `gps_l1_analyzer` — HackRF RX spectrum analyzer

Uses a **second HackRF in RX mode** to verify the transmitted signal over the air or through a cable + attenuator.

```bash
python gnuradio/gps_l1_analyzer.py
```

---

### IQ wire format

| Parameter | Value |
|---|---|
| Encoding | Signed 8-bit integers (`i8`), interleaved `[I0, Q0, I1, Q1, …]` |
| Typical default sample rate | 3 000 000 sps for GPS-only; Auto selects 5 000 000 sps with Galileo |
| Centre frequency | 1 575 420 000 Hz — GPS L1 C/A and Galileo E1 share this carrier |
| UDP packet size | 32 768 bytes = 16 384 complex samples |
| TCP | Continuous byte stream, no framing |
| GNU Radio block | `interleaved_char_to_complex(scale=1/128)` → complex float ±1.0 |

### GNU Radio installation

```bash
# Ubuntu / Debian
sudo apt install gnuradio gr-osmosdr python3-pyqt5

# Arch
sudo pacman -S gnuradio gr-osmosdr python-pyqt5

# Windows
# Install GNU Radio via the official installer (includes gr-osmosdr)
# Replace HackRF USB driver with WinUSB via https://zadig.akeo.ie/
```

---

## File layout

```
gui_sdr_gps_sim/
├── src/
│   ├── main.rs              Entry point — window, icon, fonts
│   ├── lib.rs               Module declarations; re-exports MyApp
│   ├── app/                 Application state and the actions the UI defers
│   │   ├── mod.rs           MyApp struct (serde-persisted), Default, eframe::App
│   │   ├── state.rs         AppPage / RouteSource / SimTab / AppStatus enums
│   │   ├── routes.rs        Route generation (BRouter, drawn, GeoJSON)
│   │   ├── library.rs       Route-library scan, load, edit, delete
│   │   ├── waypoints.rs     Waypoint load/save/edit/delete
│   │   └── simulation.rs    Simulator start-up and RINEX download
│   ├── ui/                  One module per page
│   │   ├── mod.rs           Per-frame update(); polls background tasks
│   │   ├── chrome.rs        Sidebar, central-panel dispatch
│   │   ├── widgets.rs       Shared headings, tables, map zoom controls
│   │   ├── notices.rs       Status-bar notices and the full notice list
│   │   ├── route.rs         Create Route page
│   │   ├── waypoints.rs     Manage Waypoints page
│   │   ├── library.rs       Route Library page
│   │   └── sim/             GPS Simulator page (dynamic/fixed/interactive/settings)
│   ├── map_plugin.rs        Map plugins (markers, route lines, editor)
│   ├── offline_map.rs       Offline OpenFreeMap tiles: local server, downloader, staleness check
│   ├── portable.rs          Portable-mode settings location (app.ron next to the exe)
│   ├── simulator/
│   │   ├── mod.rs           Public simulator API
│   │   ├── state.rs         SimSettings, SimState, SimStatus, SimOutputType
│   │   └── worker.rs        Background simulation thread entry-points
│   ├── gps_sim/             GNSS baseband signal engine (GPS / Galileo)
│   │   ├── orbit            Satellite orbit propagation (Kepler + perturbations)
│   │   ├── ionosphere       Klobuchar ionospheric delay model
│   │   ├── troposphere      Saastamoinen tropospheric delay model
│   │   ├── codegen          GPS C/A Gold code generation (PRN 1–32)
│   │   ├── galileo          Galileo E1-B/C memory codes (PRN 1–36); `cboc`/`inav` hold the CBOC tables and I/NAV encoder
│   │   ├── navmsg           GPS navigation message generation
│   │   ├── channel          Per-satellite code phase, Doppler and nav frame
│   │   ├── coords           WGS-84 / ECEF / local-tangent conversions
│   │   ├── rinex            RINEX 2/3 multi-constellation ephemeris parser
│   │   ├── signal           IQ sample accumulation (100 ms blocks)
│   │   ├── fifo             8 × 262 KB lock-free FIFO
│   │   ├── hackrf           HackRF USB TX thread
│   │   └── sim              Simulator::builder() / run()
│   ├── route/
│   │   ├── brouter.rs       Public BRouter HTTP client
│   │   ├── segment.rs       Route → 100 ms transmit points
│   │   ├── pipeline.rs      End-to-end route generation pipeline
│   │   └── geojson.rs       Routing API GeoJSON response types
│   ├── library.rs           Route library scanner
│   ├── rinex.rs             RINEX downloaders (HTTPS, FTPS, SFTP)
│   ├── updater.rs           Stable release checks and in-place updates
│   ├── waypoint.rs          Waypoint persistence
│   ├── geo.rs               Coordinate maths + CSV writer
│   ├── import.rs            GPX / KML parser
│   └── paths.rs             Data-directory resolution
├── gnuradio/                Analysis tools + GNU Radio flow graphs
│   ├── gps_nav_decode.py    Software receiver: decode a capture, solve a position
│   ├── gps_acquisition.py   Parallel code-phase acquisition search
│   └── plot_iq_file.py      Spectrum and IQ-statistics plots
├── assets/img/              Embedded UI images
├── route/                   Generated route CSVs, GeoJSON, library.json  (data dir)
├── waypoint/                Saved waypoints                              (data dir)
├── rinex/                   Downloaded RINEX navigation files            (data dir)
├── map/                     Offline OpenFreeMap cache (git-ignored; builds ship only zoom 0-4)
├── rust-toolchain           Pins Rust 1.95
├── CHANGELOG.md             Release history
└── check.sh                 Local CI script
```

---

## Building from source

```bash
# Clone
git clone https://github.com/micronyaol/gui_sdr_gps_sim
cd gui_sdr_gps_sim

# Run in debug mode
cargo run

# Build a versioned development binary
bash build.sh dev

# Build a versioned release binary
bash build.sh release

# Cross-compile a versioned release binary (optional target)
bash build.sh release x86_64-unknown-linux-gnu

# Run all CI checks (format, lint, tests)
bash check.sh
```

Use `.\build.ps1 dev` or `.\build.ps1 release` on Windows, and
`bash build.sh dev` or `bash build.sh release` on Linux and macOS. You can also
use the matching VS Code build task. Pass a Rust target as the second argument
to cross-compile.

The scripts update the version and bundle the offline world map. They require
the complete Git history; plain `cargo build` and `cargo run` do not update the
version. On Windows, install Rust and the MSVC C++ build tools, and close the app
before rebuilding.

The app restores your last coordinates, RINEX selection, and static and
interactive map views when restarted.

---

## Contributing

Contributions of any kind are welcome — bug reports, hardware compatibility reports, feature suggestions, code, documentation, and GNU Radio flow graphs.

Every change must be covered by unit tests, and `cargo clippy --workspace --all-targets --all-features -- -D warnings -W clippy::all` and `cargo test --workspace --all-targets --all-features` must pass before it is committed.

Please read [CONTRIBUTING.md](CONTRIBUTING.md) before opening a pull request. Key points:

- Run `bash check.sh` before submitting — all checks must pass.
- Keep pull requests focused on a single concern.
- Open an issue to discuss large changes before writing code.

If you find a security vulnerability, **do not open a public issue** — see [SECURITY.md](SECURITY.md) for the private reporting process.

---

## License

Licensed under the [GNU General Public License v3.0 or later](LICENSE) (`GPL-3.0-or-later`).
