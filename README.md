# Stats'nt Damage Report Overlay

A Rainbow Six Siege damage report overlay for Xbox Game Bar, plus a standalone
tray app built with Tauri 2 and Rust.

The overlay watches new `.rec` replay files, runs `recexport.exe`, and shows a
round-by-round damage report inside Game Bar.

<img width="375" height="358" alt="01-your-fights" src="https://github.com/user-attachments/assets/f7aa2566-2b85-4e63-910e-77288a24ad89" />
<img width="375" height="622" alt="02-whole-lobby" src="https://github.com/user-attachments/assets/bc722a08-52de-47a1-8d73-359122b652b6" />
<img width="375" height="615" alt="03-round" src="https://github.com/user-attachments/assets/a032e05b-1ff1-462d-ba13-4195febc11f6" />
<img width="375" height="760" alt="04-fight-breakdown" src="https://github.com/user-attachments/assets/6241f0bd-9bd7-422d-9b77-c4b007153581" />

## Install (Windows)

1. Download `Statsnt_win64_installer_v1.0.0.exe` from the **Releases** page on GitHub.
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

Silent install: `Statsnt_win64_installer_v1.0.0.exe /S`.

## Project layout

- `frontend/` - static HTML/CSS/JS report UI and local font/operator assets.
- `src-tauri/` - standalone Tauri 2 tray app (`statsnt-overlay.exe`) that hosts
  the frontend in WebView2 and runs the replay service.
- `r6-rust-overlay/` - Rust replay processor library and CLI. It calls
  `recexport.exe` and builds per-player and per-round damage data.
- `gamebar-widget/` - Xbox Game Bar widget (C#/UWP) and the single-file
  installer.

The standalone app, the Game Bar widget, and the bundled watcher use the same
processor crate. Data is stored in `%APPDATA%\statsnt.damage-report\` and the
SQLite cache is `%APPDATA%\.statsnt-data\`.

## Build from source

Requirements:

- Windows 10/11 x64 with the WebView2 Runtime
- Rust (MSVC toolchain) and the Microsoft C++ Build Tools
- Visual Studio 2022 Build Tools with the Universal Windows Platform workload
  and a Windows 10/11 SDK (for the widget)
- A code-signing certificate in `Cert:\CurrentUser\My` for MSIX signing

Build the standalone watcher first (the widget packages its release EXE):

```powershell
cargo build --release --manifest-path .\src-tauri\Cargo.toml
```

Run the standalone app:

```powershell
.\src-tauri\target\release\statsnt-overlay.exe
```

Run the Rust tests:

```powershell
cargo test --manifest-path .\src-tauri\Cargo.toml --lib
```

Restore packages, then build the widget:

```powershell
& "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\MSBuild\Current\Bin\amd64\MSBuild.exe" `
  .\gamebar-widget\R6DamageWidget\R6DamageWidget.csproj /t:Restore /p:Configuration=Debug /p:Platform=x64
& "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\MSBuild\Current\Bin\amd64\MSBuild.exe" `
  .\gamebar-widget\R6DamageWidget\R6DamageWidget.csproj /p:Configuration=Debug /p:Platform=x64
```

Bump `Version` in `Package.appxmanifest` and pass the same version to the
installer script. Windows rejects an update with an unchanged version.

Create your own signing certificate if you do not have one. The package
publisher is `CN=R6OverlayDev`, so the certificate subject must match:

```powershell
$cert = New-SelfSignedCertificate -Type CodeSigningCert -Subject "CN=R6OverlayDev" `
  -CertStoreLocation Cert:\CurrentUser\My -KeyExportPolicy Exportable
$cert.Thumbprint
```

Build the installer (re-signs the MSIX, exports the public certificate, and
compiles the setup EXE):

```powershell
powershell -NoProfile -ExecutionPolicy Bypass -File .\gamebar-widget\installer\build-installer.ps1 `
  -Version 1.0.0.15 -Release v1.0.0 -CertThumbprint <your-cert-thumbprint>
```

The setup EXE is written to
`gamebar-widget\installer\dist\Statsnt_win64_installer_v1.0.0.exe`. It is
ignored by git.

The installer source is `gamebar-widget/installer/Installer.cs`. It embeds the
signed MSIX and the public signing certificate, trusts the certificate, stops
old overlay processes, and installs the package with `Add-AppxPackage`.

## Third-party and legal notes

- `recexport.exe` (from the `r6-rec-reverse` project) is a third-party replay
  exporter. It is licensed under the MIT License, Copyright (c) 2026 SorrowXXX
  and contributors. The full text is in
  `r6-rust-overlay/LICENSE-recexport.txt`. Keep that file with any copy of
  `recexport.exe`.
- Operator icons come from r6operators (https://github.com/marcopixel/r6operators),
MIT License, Copyright (c) Marco Vockner. The license text is in
  `frontend/siege/operators/LICENSE-r6operators.txt`.
- `frontend/siege/` contains game asset files. Rainbow Six Siege names, icons,
  and images belong to Ubisoft. This project is not affiliated with or endorsed
  by Ubisoft. These assets are not covered by this project's license.

## License

The project code is licensed under GPL-3.0. See `LICENSE`.
