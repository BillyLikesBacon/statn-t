# R6 Replay Processor

A Rainbow Six Siege replay data-processing application in **Rust** built around `recexport.exe` (`r6-rec-reverse`).

## Features

- Invokes `recexport.exe -with-identity -o <output> <replay>` directly via `std::process::Command` (no shell wrapper), capturing stdout, stderr, exit code, and `exporter.log`.
- Recursively discovers exported CSV, JSON, and XLSX files without hardcoding fixed schemas.
- Preserves original exported files untouched in `_raw_export/` (or reads an existing export directory).
- Reconstructs per-player identities, per-round operator usage, canonical damage events, kills, deaths, health timelines, and validation reports.
- Prevents double-counting by using one canonical damage source (`wounds.csv` when present, otherwise `damage.csv`).
- Classifies inferred lethal bullet headshots (`HitRegion == "head" && Lethal == true && Cause == "bullet"`) separately from ordinary head-region damage.
- Generates per-player body-map PNGs (`damage-bodymap.png`) and round-level body maps.
- Caches match and player summaries in SQLite (`r6_replays.db`).

## Build

```powershell
cargo build --release
```

## Usage

Process a `.rec` file or replay directory (invokes `recexport.exe`):

```powershell
.\target\release\r6-processor.exe process ".\Match-2026-12-19_00-11-43-37952-R01.rec" --output ".\processed_output" --exporter ".\recexport.exe"
```

Process an existing `recexport.exe` output directory:

```powershell
.\target\release\r6-processor.exe process ".\output" --output ".\processed_output"
```

Validate or inspect a processed match:

```powershell
.\target\release\r6-processor.exe validate ".\processed_output\Match-<id>"
.\target\release\r6-processor.exe inspect ".\processed_output\Match-<id>"
```

## Output Structure

- `match-summary.csv`, `rounds-summary.csv`, `all-player-stats.csv`, `damage-events.csv`, `kills.csv`, `deaths.csv`, `assists.csv`
- `validation-report.csv`, `validation-report.json`, `export-manifest.json`, `generated-files-manifest.csv`
- `players/<PlayerID>/`: `player-info.json`, `player-stats.csv`, `damage-dealt.csv`, `damage-received.csv`, `wounds.csv`, `kills.csv`, `deaths.csv`, `assists.csv`, `health.csv`, `damage-bodymap.png`
- `rounds/<RoundID>/`: `damage-events.csv`, `kills.csv`, `player-bodymaps/<PlayerID>.png`

## Methodology & Limitations

- **Observed vs Inferred**: Directly exported values (e.g. `wounds.csv`, `health.csv`) are marked `observed`; shot-linked `damage.csv` is marked `probable`; lethal bullet headshots are marked `inferred`.
- **Season Warnings**: If `recexport.exe` reports a season mismatch (e.g. `Y11S4` vs `Y11S1`), it is recorded in `export-manifest.json` and `validation-report.json`.
- **Missing Statistics**: Fields that cannot be reliably derived from the export (e.g. `Assists`, `FirstKills`, `Plants`, `Defuses`, `Revives` when absent) are left blank rather than fabricated.

## Tests

```powershell
cargo test
```

## Overlay (`r6-overlay.exe`)

Launch the lightweight always-on-top damage overlay:

```powershell
.\target\release\r6-overlay.exe
```

> **Display Mode Note**: Rainbow Six Siege must be set to **Borderless** or **Windowed** mode for the overlay to appear on top of the game. Windows **Exclusive Fullscreen** bypasses the Desktop Window Manager (DWM), so a standalone always-on-top window cannot render over it without invasive DirectX/Vulkan hooking (which this application intentionally avoids).
