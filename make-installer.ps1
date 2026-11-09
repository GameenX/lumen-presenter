# Builds the Windows downloads into the "dist" folder:
#   dist\Lumen Presenter Setup.exe  - installer (Start menu + desktop shortcuts, uninstall entry)
#   dist\Lumen Presenter.exe        - portable copy: runs from anywhere, nothing to install
#
# Run from this folder:  powershell -ExecutionPolicy Bypass -File make-installer.ps1

$ErrorActionPreference = 'Stop'
Set-Location $PSScriptRoot

# Link the C runtime into the program so it runs on computers without the
# Visual C++ redistributable installed.
$env:RUSTFLAGS = '-C target-feature=+crt-static'

Write-Host 'Building the app (release)...'
cargo build --release --bin lumen_presenter
if ($LASTEXITCODE -ne 0) { throw 'App build failed' }

$app = Join-Path $PSScriptRoot 'target\release\lumen_presenter.exe'
$dist = Join-Path $PSScriptRoot 'dist'
New-Item -ItemType Directory -Force $dist | Out-Null
$payload = Join-Path $dist 'Lumen Presenter.exe'
Copy-Item $app $payload -Force

Write-Host 'Building the installer...'
$env:LUMEN_PAYLOAD = $payload
cargo build --release --features installer --bin lumen_setup
if ($LASTEXITCODE -ne 0) { throw 'Installer build failed' }
# Moved (not copied) so the build folder only holds the app itself.
Move-Item (Join-Path $PSScriptRoot 'target\release\lumen_setup.exe') (Join-Path $dist 'Lumen Presenter Setup.exe') -Force

Write-Host 'Making the portable folder...'
# "Lumen Data" next to the program switches on portable mode: the library,
# Bibles and settings are kept there instead of in the user's AppData.
$portable = Join-Path $dist 'Lumen Presenter Portable'
$data = Join-Path $portable 'Lumen Data'
New-Item -ItemType Directory -Force $data | Out-Null
Copy-Item $payload (Join-Path $portable 'Lumen Presenter.exe') -Force
@'
Lumen Presenter - portable

Copy this whole folder anywhere (a USB stick, Desktop, Documents...) and
double-click "Lumen Presenter.exe". Nothing is installed.

Your songs, playlists, Bibles and settings are saved in the "Lumen Data"
folder next to the program, so they travel with the folder. Keep the two together.

Windows may show "Windows protected your PC" the first time: click
"More info" and then "Run anyway".
'@ | Set-Content -Encoding UTF8 (Join-Path $portable 'Read me.txt')
@'
Lumen Presenter keeps your library here (portable mode). Do not delete this folder.
'@ | Set-Content -Encoding UTF8 (Join-Path $data 'About this folder.txt')
$zip = Join-Path $dist 'Lumen Presenter Portable.zip'
if (Test-Path $zip) { Remove-Item $zip -Force }
Compress-Archive -Path $portable -DestinationPath $zip

Get-ChildItem $dist | Format-Table Name, @{n='Size (MB)'; e={[math]::Round($_.Length / 1MB, 1)}}
