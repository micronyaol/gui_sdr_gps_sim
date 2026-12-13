# Copilot instructions

Architecture, module layout, lint rules, and platform-specific commands are in
[CLAUDE.md](../CLAUDE.md); follow it when changing the project.

## Changelog discipline

Before publishing changes, compare them with `CHANGELOG.md` and record missing
user-facing changes under the matching version, using `[Unreleased]` until a
version is established. Do not duplicate existing entries or invent notes for
purely internal changes.

## GPS simulator notes

- Phones may ignore ephemeris older than about two hours. Check the RINEX file's
  date when investigating a missing fix.
- BKG publishes final `BRDC00IGS_R_*` files days late; current-day data may be in
  `BRDC00WRD_S_*` or `BRDC00WRD_R_*`.
- Signal generation must keep pace with the sample rate or the HackRF can
  underrun. Prefer release builds for hardware tests.
- Galileo defaults to 15 MSPS; use about 5 MSPS when real-time generation is
  needed (BOC(6,1) is dropped at that rate).

## Development loop

- On Windows, close the app before rebuilding if its executable is running;
  Windows locks the binary.
- Remove temporary examples and large generated IQ files when finished.
- Update `README.md` and `CLAUDE.md` when project behavior changes.
