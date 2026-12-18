# Changelog

All notable changes to this project are documented here.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

Version headings follow Cargo versions recorded in the repository. The `+N`
suffix is build metadata, not a separate feature release.

## [Unreleased]

### Changed

- Start HackRF transmission immediately when the simulator's Start button is clicked.

## [1.5.5+95] — 2026-12-18

### Added

- Add a "GitHub mirror" RINEX source fed by an hourly GitHub Action that publishes the latest RINEX 2 and RINEX 3 files to the `rinex-data` branch.
- Add an automatic baseband filter option.

### Changed

- Enable RINEX automatic updates by default.
- Remove the PortaPack C8 output hint text.

### Fixed

- Avoid failing app updates when the existing executable backup is locked.
- Translate IQ and PortaPack C8 save-dialog filters into Russian and clarify Russian status messages and RINEX download controls.

## [1.4.8+92] — 2026-12-17

### Added

- Status bar notices now share one renderer: each side shows its most urgent notice (errors and in-progress work first), with a "+N more" button at the right edge that opens a flyout listing all notices.
- App update notices (available, downloading, ready to install, error) appear in the status bar like the RINEX notice. Dismiss hides an available update until a newer version is published; installing is disabled while a simulation runs.
- RINEX downloads query all configured sources for a day at the same time and download from the first server that has the file. Within a source, the preferred file is still tried first.
- RINEX 3 downloads add UCSD SOPAC (`garner.ucsd.edu`) as a source for the IGS merged multi-GNSS file. Saved settings pick it up automatically.
- RINEX downloads add ESA GSSC (`gssc.esa.int`, SFTP port 2200, anonymous login) as a source for both RINEX 2 and RINEX 3 files. Saved settings pick it up automatically.

### Changed

- RINEX 3 downloads from CDDIS use anonymous FTPS (`/pub/gnss/data/daily/`) instead of HTTPS, which returned the Earthdata login page. The retired CDDIS HTTPS source is removed from saved settings.

- The RINEX "Sources…" window no longer offers source ordering. Source order does not affect which server wins; the first server to reply does.
- Console output (dev builds) shows app info and RINEX download details by default; set `RUST_LOG` to override.

### Fixed

- RINEX downloads no longer fail when the first server to reply sends a file that is not valid RINEX. HTML pages, such as the Earthdata login page that CDDIS redirects to, no longer win the race, and the remaining servers for that day are tried.
- RINEX downloads no longer stall at 100% when a slower CDDIS FTPS query is still running after another server wins the race.
- RINEX auto-update no longer requests the same file again every 15 minutes after a successful download that is still stale; it waits 60 minutes, and the 15-minute retry applies only after a failed download. While waiting, the status bar says the server has no newer data yet instead of offering the same update.
- App update check errors are shown in the status bar again.
- Status-bar messages are one line each and the bar never grows taller: long errors are truncated with the full text in a tooltip, and the window lists every notice. Warning text is readable in the light theme.
- A RINEX download shows one status message while it runs instead of also showing the stale-data advisory.
- Status-bar errors (portable settings, location, RINEX, map, route import and route generation) now appear in the left column as inline errors, with one colour rule for every notice severity.
- Serialize Mayhem serial-console access so the USB monitor cannot hold the
  port open while a mode-switch action sends its command.
- Retry PortaPack firmware-info reads after USB reset so a newly reconnected
  Mayhem console can finish starting before the device check reports failure.
- Distinguish HackRF USB access failures from disconnects, preserve raw errors in
  expandable details, and never restart RF output after a reconnect.
- Restore usable window dimensions when saved window settings contain an undersized window.
- Fix Windows update installation rejecting valid staged paths.
- Localize Russian status-bar error labels and the installer failure title, and clarify Russian tooltips.
- Disable collapse controls on all application windows.
- Prevent resizing the application window below 800 × 600 logical pixels.
- Fixed a startup crash when the window initially reports zero width.
- Reject invalid route speeds, unsafe route names and invalid simulator coordinates.
- Report HackRF transfer failures and GPS generation thread panics.
- Detect the Windows system directory regardless of path letter casing.
- Bound route generation memory, reject Windows device names, and prevent
  library entries from deleting files outside the route directory.

### Added

- A non-transmitting Device Check in HackRF Settings, with firmware and USB
  access status, automatic USB connect/disconnect detection, rescan, and
  relevant Windows/Linux setup guidance.
- Detect connected PortaPack Mayhem firmware and offer an explicit action to
  switch to HackRF mode through its USB serial console; display the Mayhem
  firmware version when available. In HackRF mode, offer separate USB reset
  and Switch to PortaPack actions. Reset HackRF switches back to HackRF mode if
  the USB reset first boots into Mayhem; Switch to PortaPack verifies Mayhem
  mode. Neither action starts RF transmission.
- An About window in the sidebar with the application version and links to GitHub,
  the license, release notes and issue tracker.
- Stable GitHub release checks with verified downloads and user-confirmed
  in-place installation from the application settings.
- **RINEX Updates** can automatically download navigation data when the selected
  file is missing or out of date, and rechecks the selected file between download
  attempts. Automatic updates are off by default.

### Changed

- New installations default to HackRF; RF transmission still requires
  confirming the RF-start dialog.
- Switch desktop and vector map rendering to WGPU. Simulator controls use drawn icons instead of bundled emoji fonts.
- Trim unused dependency features to reduce executable size.
- Disable text selection on static UI labels while preserving editable text fields.
- Closing the app now cancels an in-progress offline-map download instead of
  leaving its worker running on a slow or unavailable network.
- Closing the app no longer waits for stalled map tile or background runtime
  work, and requests any running simulation to stop.
- Release archives now include the global offline map overview when available.
- The simulator start time now defaults to the current UTC time; clearing the
  field still uses the first epoch in the RINEX file.
- Static simulation loops now default to 900 seconds per pass.

## [1.2.5+59] — 2026-12-11

### Added

- **PortaPack C8 output** for Mayhem GPS Sim: writes interleaved 8-bit IQ and a
  matching `.TXT` metadata file with GPS L1 frequency and sample rate.
- **Live output details** in the status bar, including sink, destination or RF
  settings, sample rate and cumulative output data.

### Changed

- PortaPack C8 uses the same Auto/manual sample-rate setting as HackRF; 2.6 MSPS
  remains available for PortaPack compatibility.
- HackRF-specific settings appear only when HackRF is selected. The status bar
  no longer shows a fallback message when there is nothing to report.

## [1.2.3+53] — 2026-12-11

### Added

- **Offline maps** with a cached global overview and regional detail, download
  progress, and map freshness/update status. Platform builds bundle the global
  overview; regional tiles remain local to the downloaded area.

### Changed

- Map views share one tile cache while retaining separate pan and zoom state.
- The map palette has clearer land, water, road and boundary contrast with
  sparse place labels. Large route overlays are simplified and batched to keep
  map interaction responsive.

### Fixed

- Maps show the bundled world view while first-run location lookup is pending,
  avoiding blank cached tiles when starting offline or when lookup fails.

## [1.2.2+31] — 2026-12-11

### Added

- **Portable settings** stored beside the executable, with migration from
  existing per-user settings and an option to switch back.
- First-run defaults for the initial page and map view; an approximate
  IP-based location may center the map without changing simulation coordinates.

## [1.2.1+20] — 2026-12-11

### Added

- **Configurable RINEX download sources and priorities** for GPS RINEX 2 and
  multi-GNSS RINEX 3. Downloads try the selected sources for today and up to
  seven earlier UTC days, and show source and freshness status.
- RINEX 2 sources include CDDIS, UCSD SOPAC and BKG stations; RINEX 3 sources
  include BKG, CDDIS, IBGE and the BKG ABPO station. BKG's current-day merged
  data can come from real-time `BRDC00WRD_*` files before the final
  `BRDC00IGS_R` file is published.

## [1.1.8+14] — 2026-12-10

### Fixed

- The initial window is clamped to the available screen size.

## [1.1.7+13] — 2026-12-10

### Added

- An IQ output file picker and manual selection of a destination path.

### Changed

- Route terminology was simplified in the interface and documentation.
- Data folders were renamed to `route/`, `waypoint/` and `rinex/`.

## [1.1.6+12] — 2026-12-10

### Added

- **English and Russian interface**, with a saved language selector and a
  locale-based first-run default.
- Cross-platform versioned development and release build scripts.

### Changed

- Route generation now uses the public online BRouter service instead of
  OpenRouteService. Walking, cycling and car profiles are supported without an
  account or API key.

## [1.1.4+10] — 2026-12-10

### Changed

- Updated the application icon and removed unused artwork.

## [1.1.3+8] — 2026-12-10

### Added

- A shared **RINEX Navigation Data** group in simulator Settings for choosing a
  format, selecting a file and downloading GPS RINEX 2 or multi-GNSS RINEX 3.
- RINEX downloads fall back to earlier days (up to seven); GPS uses CDDIS FTPS
  with HTTPS fallback, while multi-GNSS tries BKG and then CDDIS.
- Automatic constellation selection based on the selected navigation file and
  persisted simulator settings, locations, sample rate, start time and map
  views, including the last page and simulator tab.
- Global Start and Stop controls in the simulator header, shared across modes.
- A compact icon navigation rail and resizable map/control layouts.
- Map zoom by wheel or controls, selected-position and interactive steering
  markers, and a keyless dark OpenFreeMap basemap alongside the light OSM map.
- A Windows VS Code release-build task and manual sample rates down to
  1.25 MSPS in 50 kHz steps; rates below GPS Nyquist can alias the signal.
- **Full Galileo E1 CBOC(6,1,1/11)** waveform generation, with 15 MSPS preferred
  for the full waveform; lower rates drop the BOC(6,1) component with a warning.
- GGTO, GST-UTC and ionosphere handling from RINEX 3, Galileo I/NAV word types
  0–10, and an option to enable or disable tropospheric delay.

### Removed

- The Home page.
- BeiDou B1C generation and RINEX support.
- The top menu bar and ORS key dialog. RINEX controls moved to Settings, and an
  ORS key was read from `ORS_API_KEY` instead of being entered in the app.

### Fixed

- RINEX 3.05 parsing now skips unsupported constellation records correctly,
  preserving GPS ephemerides after five-line GLONASS records.
- Mixed-constellation navigation files preserve ephemerides when records share
  an epoch.
- GPS + Galileo IQ generation keeps pace at 5 MSPS, preventing HackRF underruns.
- Map attribution remains visible in resizable, scrolled layouts; long selected
  RINEX paths no longer stretch the selection label.

### Changed

- The troposphere model is now Saastamoinen (previously Hopfield); 8-bit output
  saturates instead of wrapping.
- The GPS simulator UI uses a shared RINEX selection across its modes.

## [0.2.1] — 2026-09-03

### Fixed

- **The app could not create its own directories when launched from a shortcut.**
  `umf/`, `waypoint/` and `Rinex_files/` were resolved against the process
  working directory, which a desktop or Start-menu launcher leaves at
  `C:\Windows\system32`. Downloading a RINEX file there failed with
  *"Cannot create 'C:\Windows\system32\Rinex_files': Toegang geweigerd.
  (os error 5)"*, and the same happened for every generated route and waypoint
  file. All three directories now hang off a data root that is resolved once and
  probed for writability: `$GUI_SDR_GPS_SIM_DATA_DIR`, then the working
  directory (skipped when it is a filesystem root or lives under `%SystemRoot%`,
  so an elevated run does not litter the Windows directory either), then the
  folder holding the executable, then the per-user data folder. See
  [Where files are stored](README.md#where-files-are-stored).

## [0.2.0] — 2026-09-03

**Receivers can now get a position fix.** Every release before this one produced
a signal that a GPS receiver would acquire and track and then quietly discard.
Seven separate defects in the navigation data layer and the pseudorange model
each prevented a fix on their own, and none of them was visible to a spectrum
plot or an acquisition search — which is why they survived so long.

Verified end to end against a real phone and against a second HackRF: the phone
now locks and reports a position roughly 10 m from the simulated point.

### Fixed — navigation message

- **SV health was broadcast as "bad" for every satellite.** The L2-code flag,
  URA and SV health sat at the wrong bit offsets in subframe 1 word 3, putting
  the L2 flag on the health field's MSB. IS-GPS-200 Table 20-VII reads that as
  *"some or all navigation data are bad"*, so receivers dropped every satellite
  after tracking it perfectly.
- **Subframe 1's clock block was three words early.** TGD, IODC, `toc`, `af0`,
  `af1` and `af2` were written into words 4–7 instead of 7–10, and words 7–9
  were then overwritten with filler. Receivers read their clock corrections out
  of the alternating dummy pattern.
- **The split 32-bit orbital elements carried the wrong byte.** M0, e, √A, Ω0,
  i0 and ω are each split into an 8-bit MSB field and a 24-bit LSB field; the
  MSB field was packed from the *low* byte of the scaled integer, placing the
  decoded orbit thousands of kilometres away.
- **The navigation frame ran 30 s behind the signal.** A channel starting inside
  the final subframe of a frame reached its first wrap before the next frame had
  been prepared, and the wrap silently re-transmitted the old frame. Every frame
  afterwards stayed exactly one frame behind.
- **Subframe 4 page 18** (ionosphere and UTC) had its α/β coefficients shifted a
  word, A₀/A₁ swapped and split at the wrong bit, `tot` unscaled, and the
  wrong page SV ID.

### Fixed — time, ephemeris and pseudoranges

- **`StartTime::Now` did not mean now.** It computed the current GPS time and
  then discarded it for the RINEX file's first epoch, stamping a run started at
  22:00 with a timestamp from midnight. Receivers holding network time or cached
  assistance data reject that.
- **Ephemeris selection could pick a one-satellite set.** Broadcast files group
  records by epoch and satellites do not upload together, so a day's file
  routinely ends with a set holding a single satellite. Selection now merges
  per satellite — each contributes its own most recent record.
- **The analytic range rate was wrong by up to 5.5 m/s per satellite.** `dν/dt`
  was written through sin ν and cos ν, an expression that collapses
  algebraically to plain `dE/dt` and cancels the eccentricity factor entirely.
- **The code phase was integrated, never re-anchored.** It is now reset from the
  current pseudorange at the top of every 100 ms step, and the Doppler is
  derived as a backward difference of that pseudorange — which also captures the
  *receiver's* own motion, something the satellite-velocity projection cannot
  express. Routes now follow their path instead of drifting off it.

Measured on a 75 s static capture, before → after: position scatter
28.7 / 3.2 / 38.4 m East/North/Up → **0.7 / 0.4 / 0.8 m**; horizontal drift
98.5 m over 48 s → **1.3 m over 31 s**. On a 15 m/s route: fitted speed
15.03 m/s against 15.00 true, 0.26 m along-track misfit.

### Fixed — transmission

- **Generation was paced by a wall clock on top of FIFO back-pressure**, which
  can only ever run slower than the hardware consumes. Measured at 0.35 % slow —
  enough to drain the FIFO and then underrun the HackRF on every buffer. Pacing
  is now left to back-pressure, as in the C reference; a 45 s scenario generates
  in about 6 s instead of 45.

### Added

- `gnuradio/gps_nav_decode.py` — a complete software receiver over an IQ
  capture: acquire, track, decode the navigation message, form pseudoranges and
  solve for position. Acquisition cannot tell you whether a receiver will fix;
  this can. See [Verifying a capture](README.md#verifying-a-capture).
- A warning, shown in the app and not only in the log, when the ephemeris is
  more than two hours past its reference time. IS-GPS-200 gives a 4-hour curve
  fit, so an ephemeris is only valid for `toe ± 2 h` and a strict receiver
  discards it beyond that.

### Changed

- Default TX VGA gain is now **47 dB** rather than 20 dB. 20 dB is well below
  what a receiver needs over the air. Existing installations keep their saved
  value; change it once in *Settings*.

## [0.1.1] — 2026-06-01

### Added

- Simultaneous GPS L1 C/A, BeiDou B1C and Galileo E1 signal generation.
- GNU Radio tools for generating, plotting, acquiring and analyzing GPS IQ
  captures.

### Changed

- Improved signal generation and HackRF transmission behavior to help receivers
  acquire and track the simulated signal.

## [0.1.0] — 2026-03-21

First public release. GPS L1 C/A simulation, route creation via
OpenRouteService, GeoJSON/GPX/KML import or map drawing, waypoint management,
and HackRF / file / UDP / TCP output.

[1.2.5+59]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/3cb819a...f9ef138
[1.2.3+53]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/f5af8c1...3cb819a
[1.2.2+31]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/0437acf...f5af8c1
[1.2.1+20]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/72eade2...0437acf
[1.1.8+14]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/08b65b6...72eade2
[1.1.7+13]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/089ca98...08b65b6
[1.1.6+12]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/7cfaaa1...089ca98
[1.1.4+10]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/400260c...7cfaaa1
[1.1.3+8]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/v0.2.1...400260c
[0.2.1]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/v0.2.0...v0.2.1
[0.2.0]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/v0.1.0...v0.2.0
[0.1.1]: https://github.com/micronyaol/gui_sdr_gps_sim/compare/v0.1.0...cd1a9b5
[0.1.0]: https://github.com/micronyaol/gui_sdr_gps_sim/releases/tag/v0.1.0
