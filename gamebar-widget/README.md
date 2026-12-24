# Stats'nt Game Bar Widget

The Game Bar widget for the Stats'nt damage report overlay.

## Use the installer

Download `R6DamageOverlaySetup.exe` from the **Releases** page on GitHub. Run
it as administrator. The installer adds the package certificate to the local
machine trust stores, installs the MSIX package, and stops old overlay
processes. Use `/S` for a silent install.

Open Xbox Game Bar with **Win+G**, open the widget menu, then pick
**R6 Damage Overlay** and pin it.

## Build and install manually

1. Build the standalone watcher release EXE first:
   `cargo build --release --manifest-path ..\..\src-tauri\Cargo.toml`
2. Open `R6DamageWidget/R6DamageWidget.csproj` in Visual Studio 2022 and
   deploy it with platform **x64**, or build it with MSBuild.
3. To build the single-file setup EXE, run
   `installer/build-installer.ps1 -Version <version> -CertThumbprint <thumbprint>`.
   The script needs a matching certificate in `Cert:\CurrentUser\My`. See the
   root README for how to create a test certificate and build the installer.

Bump `Version` in `Package.appxmanifest` for each package change, or Windows
rejects the update with error `0x80073CFB`.

The widget loads `Frontend\` and starts `Watcher\statsnt-overlay.exe` as a
full-trust process. `Watcher\recexport.exe` is bundled next to it.
