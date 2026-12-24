# Stats'nt Damage Report Overlay

A Rainbow Six Siege damage report overlay for Xbox Game Bar, plus a standalone
tray app built with Tauri 2 and Rust.

The overlay watches new `.rec` replay files, runs `recexport.exe`, and shows a
round-by-round damage report inside Game Bar.

## Install (Windows)

1. Download `R6DamageOverlaySetup.exe` from the **Releases** page on GitHub.
2. Run it as administrator. Windows may show a SmartScreen warning because the
   setup EXE is not code-signed. Choose **More info > Run anyway**.
3. Open Xbox Game Bar with **Win+G**, then pick **R6 Damage Overlay** from the
   widget menu and pin it.
4. Play a match in Rainbow Six Siege. New replays are processed on their own.

The installer trusts its self-signed package certificate automatically. No
extra setup is needed. It needs Windows 10 19041 or newer and the WebView2
Runtime (included in Windows 11 and up-to-date Windows 10).

Replays are read from the standard Siege replay folder. If your replay or
Ubisoft Connect folder is in another place, edit `replay-service.json` in
`%APPDATA%\statsnt.damage-report\`.

Silent install: `R6DamageOverlaySetup.exe /S`.

## Third-party and legal notes

- `recexport.exe` (from the `r6-rec-reverse` project) is a third-party replay
  exporter. It is licensed under the MIT License, Copyright (c) 2026 SorrowXXX
  and contributors. The full text is in
  `r6-rust-overlay/LICENSE-recexport.txt`.
- `frontend/siege/` contains game asset files. Rainbow Six Siege names, icons,
  and images belong to Ubisoft. This project is not affiliated with or endorsed
  by Ubisoft. These assets are not covered by this project's license.

## License

The project code is licensed under GPL-3.0. See `LICENSE`.
