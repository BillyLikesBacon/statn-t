param(
    [string]$Version = '1.0.0.15',
    [string]$Release = 'v1.0.0',
    [string]$CertThumbprint = '692FAAA07D4BA9442AC3215002B87348181250E8'
)

$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot
$repo = Split-Path -Parent $root
$msix = Join-Path $root "R6DamageWidget\AppPackages\R6DamageWidget_${Version}_x64_Debug_Test\R6DamageWidget_${Version}_x64_Debug.msix"
if (-not (Test-Path $msix)) {
    throw "MSIX not found: $msix. Build the widget project first."
}

$work = Join-Path $PSScriptRoot 'build'
New-Item -ItemType Directory -Force -Path $work | Out-Null
$signedMsix = Join-Path $work 'R6DamageWidget.msix'
Copy-Item $msix $signedMsix -Force

$signtool = Get-ChildItem 'C:\Program Files (x86)\Windows Kits\10\bin' -Recurse -Filter signtool.exe -ErrorAction SilentlyContinue |
    Where-Object { $_.FullName -match '\\x64\\' } | Sort-Object FullName -Descending | Select-Object -First 1
if (-not $signtool) {
    throw 'signtool.exe was not found in the Windows Kits.'
}
& $signtool.FullName sign /fd SHA256 /sha1 $CertThumbprint $signedMsix
if ($LASTEXITCODE -ne 0) {
    throw "signtool failed with exit code $LASTEXITCODE."
}

$cert = Get-ChildItem Cert:\CurrentUser\My | Where-Object { $_.Thumbprint -eq $CertThumbprint } | Select-Object -First 1
if (-not $cert) {
    throw "Signing certificate $CertThumbprint was not found in Cert:\CurrentUser\My."
}
$cer = Join-Path $PSScriptRoot 'R6OverlayDev.cer'
Export-Certificate -Cert $cert -FilePath $cer -Type CERT | Out-Null

$csc = 'C:\Windows\Microsoft.NET\Framework64\v4.0.30319\csc.exe'
if (-not (Test-Path $csc)) {
    throw 'csc.exe (.NET Framework 4.x) was not found.'
}
$dist = Join-Path $PSScriptRoot 'dist'
New-Item -ItemType Directory -Force -Path $dist | Out-Null
$out = Join-Path $dist "Statsnt_win64_installer_$Release.exe"
& $csc /nologo /target:winexe /platform:anycpu `
    "/win32manifest:$(Join-Path $PSScriptRoot 'app.manifest')" `
    "/resource:$signedMsix,R6DamageWidget.msix" `
    "/resource:$cer,R6OverlayDev.cer" `
    /reference:System.Windows.Forms.dll /reference:System.Drawing.dll `
    "/out:$out" `
    (Join-Path $PSScriptRoot 'Installer.cs')
if ($LASTEXITCODE -ne 0) {
    throw "csc failed with exit code $LASTEXITCODE."
}
Write-Output ("BUILT " + $out)
