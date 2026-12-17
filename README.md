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
| **Interface language** | Defaults to Russian for a Russian system locale, otherwise English. Use the **EN/RU** button in the left sidebar to change it; the choice is saved and used by the update installer. Technical error details may remain in their original language. |
| **Text selection** | Static UI text cannot be selected; editable text fields remain selectable. |
| **About** | Use the info button below the theme selector to see the app version and links to GitHub, the license, release notes, and issue tracker. App windows stay expanded. |
| **Window size** | Saved window sizes below 800 × 600 logical pixels are enlarged on startup, up to the monitor size. |
| **Portable settings** | By default, settings are stored beside the executable and existing per-user settings are migrated on first launch. Switch to per-user settings in GPS Simulator → Settings. |
| **Initial map view** | On first launch, the app requests an approximate location from `https://ipwho.is/` to center its maps. The service receives your IP address. Simulation coordinates are not changed. If the lookup fails, it retries at the next launch. |
| **Offline maps** | Download a global overview and regional map detail for offline use. The app shows download progress and map freshness; platform builds bundle the global overview. Map downloads stop when the app closes, without waiting for stalled tile requests. |
| **Multi-constellation** | Simultaneous GPS L1 C/A and Galileo E1-B signals — all at 1575.42 MHz, combined in one IQ stream |
| **Dynamic simulation** | Simulate a moving receiver following a pre-recorded route at a configurable speed |
| **Static simulation** | Hold a fixed geographic position; loop indefinitely for continuous testing |
| **Interactive simulation** | Steer the receiver position in real time using keyboard controls |
| **Live map tracking** | Watch the simulated position move along the route on an OpenStreetMap map during playback |
| **Satellite sky plot** | See which satellites are visible, their azimuth and elevation, updated every second |
| **BRouter route generation** | Fetch a walking, cycling, or driving route from the public BRouter service without an API key |
| **Draw on map** | Click to place and drag route vertices interactively |
| **GPX / KML import** | Load tracks recorded by GPS devices or exported from mapping tools |
| **GeoJSON import** | Load any LineString GeoJSON as a route |
| **Waypoint manager** | Store, organise, filter, and reuse named geographic coordinates |
| **Route library** | Browse, preview, edit, and delete generated routes |
| **HackRF output** | Transmit directly via a connected HackRF One |
| **IQ file output** | Save raw 8-bit IQ samples to a binary file for offline use |
| **UDP / TCP streaming** | Stream IQ samples over the network for GNU Radio or other tools |
| **RINEX download** | Download broadcast ephemerides from configurable GPS RINEX 2 and multi-GNSS RINEX 3 sources |
| **Advanced signal control** | Constellation selection, ionospheric model, elevation mask, PRN blocking, oscillator offset, leap seconds, fixed gain |
| **PortaPack output** | Create Mayhem GPS Sim `.C8` IQ files with matching `.TXT` metadata |
| **Automatic sample rate** | Select an appropriate sample rate automatically for GPS-only or GPS + Galileo, or set it manually for supported outputs |
| **Live output status** | See the selected sink, destination or RF settings, sample rate, and cumulative output data while a simulation runs |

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

Extract and run the binary. The archive includes the bundled global offline map
overview; regional map detail is downloaded on first use. No installer required.
The app checks for stable releases at startup. In **GPS Simulator → Settings →
Application Settings**, download an available update and choose **Restart to
install**; installation replaces the app and bundled global map while keeping
your settings, routes, waypoints, and downloaded data. The app must be in a
folder where your user account can write.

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

Release builds include a world overview; regional detail can be downloaded for
offline use (about 94 MB). Download progress appears in the status bar. The app
warns when the map is over six months old; update it under **Settings → Offline
base map**.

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
copied there on first launch. In **GPS Simulator → Settings**, disable portable
mode to use the per-user settings directory instead. Changing the option copies
current settings to the selected location, which is loaded on the next launch.
Route, waypoint, and RINEX data continue to use the data-directory rules above.

The working directory is skipped when it is a filesystem root or sits under the
Windows directory: a Start-menu shortcut with no working directory set starts the
process in `C:\Windows\system32`, which is why earlier versions reported
*"Cannot create 'C:\Windows\system32\rinex': Access denied (os error 5)"*.

---

## Quick start

1. **Launch the app** and navigate to the **GPS Simulator** page using the left sidebar.
2. **Select a RINEX file** — in **GPS L1 C/A Simulator → Settings → RINEX Navigation Data**, browse for a navigation file or download today's GPS RINEX 2 (CDDIS) or multi-GNSS RINEX 3 (BKG) file.

   Download it *shortly before you transmit*. An ephemeris is only valid for about two hours either side of its reference time — beyond that a strict receiver discards it and will never report a position, however clean the signal looks. The app warns you when the file it loaded is more than two hours stale.
3. **Create a route** (optional for static mode) — go to **Create Route**, draw a path on the map or fetch one from the public BRouter service, set a speed, and click *Generate Route CSV*.
4. **Select the route** — back on the GPS Simulator page, click the route in the Route Library table.
5. **Click Start** — the simulation begins. Watch the position marker move along the route on the live map.
6. **Check your GNSS receiver** — it should start acquiring satellites and reporting a position within 30–60 seconds, depending on the device. Multi-constellation receivers may acquire faster thanks to the additional Galileo signals.

On map pages, drag the vertical divider to resize the map and controls. The controls scroll independently.
Use the mouse wheel over a map to zoom, or use its zoom buttons. Selected positions are marked on the map;
in Interactive mode, an orange marker indicates the last steering click while running.
The last page, simulator tab, sample rate and scenario start time are remembered between sessions.

---

## GPS Simulator

Navigate to the **GPS Simulator** page using the left sidebar. The page has four tabs: **Dynamic**, **Static**, **Interactive**, and **Settings**.

### Dynamic mode

Simulates a receiver moving along a route loaded from a CSV file.

**Steps:**

1. **RINEX navigation file** — use **RINEX Navigation Data** in the Settings tab to select a `.nav` / `.rnx` file, or **RINEX Updates** to download broadcast ephemeris. The selected file applies to all simulator modes. Downloads are saved to `rinex/` in the [data directory](#where-files-are-stored).
   - **RINEX 2 GPS** downloads from [NASA CDDIS](https://cddis.nasa.gov/), [UCSD SOPAC](https://garner.ucsd.edu/pub/rinex/), or [BKG GPS stations](https://igs.bkg.bund.de/root_ftp/IGS/obs/). BKG station files may be less complete than merged files.
   - **RINEX 3 multi-GNSS** (the default) uses the [BKG IGS archive](https://igs.bkg.bund.de/root_ftp/IGS/BRDC/), CDDIS over anonymous FTPS, [ESA GSSC](https://gssc.esa.int/) over SFTP, [IBGE](https://geoftp.ibge.gov.br/informacoes_sobre_posicionamento_geodesico/rbmc/dados_RINEX3/), [UCSD SOPAC](https://garner.ucsd.edu/pub/rinex/), or the BKG ABPO station. Today's merged file is usually a real-time merge (`BRDC00WRD_*`); the final `BRDC00IGS_R` is published later. Station files may be less complete than merged files. A phone rejects ephemeris older than about 2 hours, so download a fresh file before transmitting.
   - **Sources…** lists the servers for each format. For each UTC day, starting with today and going back up to seven days, the app queries all listed servers at the same time and downloads from the first one to reply with the file.
   - **Update automatically** is off by default. When enabled, the app checks the selected file on launch and every five minutes while idle, even between download attempts. It downloads using the configured format and sources only if the file is missing or its median GPS ephemeris age exceeds two hours. Updates wait for any running simulation to stop. After a failed attempt, the next automatic attempt waits at least 15 minutes. After a successful download that is still stale, the next attempt waits at least 60 minutes.
   The format choice controls downloads only; it does not change the selected file.

2. **Select a route** — either:
   - Click a row in the **Route Library** table to auto-fill the path and preview the route on the map, or
   - Click *Browse* next to *Route CSV* to select a compatible `.csv` file manually.

3. Click **Start**. The live map shows the current simulated position moving along the route. A progress bar and bytes-sent counter update in real time.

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
2. Enter **Latitude** and **Longitude** in decimal degrees and **Altitude** in metres above the WGS-84 ellipsoid.
3. Optionally enable **Loop** and set a duration in seconds (default: **900 s**) — the simulation restarts automatically when a pass ends, incrementing a loop counter.
4. Click **Start Loop**.

---

### Interactive mode

Move the simulated receiver position in real time while the simulation is running. Useful for live demonstrations or manual testing.

The starting position has the same coordinate limits as [Static mode](#static-mode).

**Steps:**

1. Select the RINEX navigation file.
2. Set a starting **Latitude**, **Longitude**, and **Altitude**.
3. Set the **Step size** (metres moved per key press) and initial **Heading** (degrees).
4. Click **Start** and use the on-screen arrow controls or keyboard to steer the position.

---

### Simulator settings

The **Settings** tab applies to all three modes. Settings are remembered across restarts and take effect the next time a simulation is started. When HackRF is selected, its settings block shows the live USB connection status and firmware (`HackRF <version> OK`), with a Rescan button and platform-specific driver or permission guidance when access fails. The app detects whether the device is in Mayhem-console or HackRF USB mode. In Mayhem mode it shows the firmware version and **Switch to HackRF mode**, which sends Mayhem's `hackrf` console command. In HackRF mode it offers **Reset HackRF** and **Switch to PortaPack** separately. Reset HackRF returns the device to HackRF mode: if the USB reset boots a PortaPack into Mayhem, the app sends Mayhem's `hackrf` command and verifies HackRF mode. Switch to PortaPack sends the USB reset and reports success only if the Mayhem console reappears. These controls never start RF transmission. The device check retries transient firmware-info reads after Mayhem reconnects. The app automatically detects USB connection and disconnection events and does not restart transmission. HackRF RF controls appear only when HackRF is selected; sample-rate controls are also available for PortaPack C8. HackRF is the default output, and **Start RF output** requires explicit confirmation before transmission begins.

#### SDR output

| Setting | Description |
|---|---|
| **Output type** | Where to send the IQ samples — see [SDR output options](#sdr-output-options) below |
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
| **Baseband filter (Hz)** | HackRF filter bandwidth. Enabled to override the automatic selection; otherwise it is set automatically. |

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
| **HackRF** (default) | Transmit via a connected HackRF One after confirming **Start RF output**. Uses the TX VGA gain and amp settings above. |
| **IQ File** | Write raw signed 8-bit interleaved IQ samples to a binary file (`[I0, Q0, I1, Q1, …]`). |
| **PortaPack C8** | Write a `.C8` file for the Mayhem GPS Sim app and a matching `.TXT` file containing the GPS L1 centre frequency and selected sample rate. Uses the same Auto/manual sample-rate setting as HackRF; 2.6 MHz can be selected manually for PortaPack compatibility. Copy both files into the SD card's `GPS/` folder. Galileo at 2.6 MSPS has a truncated spectrum; use GPS-only for full-band PortaPack playback. |
| **UDP stream** | Stream IQ bytes to a UDP destination (e.g. `127.0.0.1:4567`). Packets are 32 768 bytes. |
| **TCP server** | Open a TCP server on the specified port. The app waits for a client, then streams IQ bytes continuously. |
| **Null** | Generate the signal but discard all output. Useful for benchmarking or testing without hardware. |

While a simulation is running, the left side of the bottom status bar shows the selected output sink, its destination or RF settings, sample rate, and cumulative output data.

The right side of the status bar shows notices: RINEX and offline-map updates, and app update availability, download, and install-ready states. Errors from portable settings, location, RINEX, map, route import and route generation appear on the left. Up to two advisories show inline; working and error notices always show. A **+N more** button at the right edge opens a flyout listing all notices. An available update can be dismissed for that version. Installing an update waits until no simulation is running.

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

The route is saved to `./route/` and appears immediately in the Route Library.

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
1. Select **GeoJSON File** as the source.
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
1. Select **Import GPX/KML** as the source.
2. Click *Browse* and open a `.gpx` or `.kml` file.
3. The track appears on the map.
4. Click **Generate Route CSV**.

---

## Manage Waypoints

Navigate to **Manage Waypoints** using the left sidebar.

Waypoints are named geographic coordinates that can be quickly selected as the start, via, or end point when creating routes — saving you from typing coordinates repeatedly.

| Action | How |
|---|---|
| **Add** | Fill in name, description, and coordinates (`lat, lon`) and click *Add* |
| **Pick from map** | Click a location on the map to fill coordinates automatically |
| **Edit** | Click *Edit* on any row to re-open the form with existing values |
| **Delete** | Click *Delete* on any row |
| **Filter** | Type in the search box to filter by name or description |
| **Sort** | Click any column header; click again to reverse |

Waypoints are saved to the `waypoint/` folder of the [data directory](#where-files-are-stored) and persist across sessions.

---

## Route Library

Navigate to **Route Library** using the left sidebar.

Shows all route CSV files found in `./route/` with their distance, estimated duration, and velocity.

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
# generate a capture (Settings → Output type → IQ File), then:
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
│   ├── rinex.rs             RINEX downloaders (CDDIS FTPS, BKG HTTPS)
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
