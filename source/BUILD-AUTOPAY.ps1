$ErrorActionPreference = 'Stop'
Set-Location -LiteralPath $PSScriptRoot
if (-not (Get-Command cargo -ErrorAction SilentlyContinue)) {
    throw 'Cargo was not found. Install Rust with rustup and Visual Studio C++ Build Tools, then reopen PowerShell.'
}
if ($env:PANDAKEA_PHOTOS) {
    if (-not (Test-Path -LiteralPath $env:PANDAKEA_PHOTOS -PathType Container)) { throw 'PANDAKEA_PHOTOS is not a directory.' }
} else {
    Write-Warning 'PANDAKEA_PHOTOS is not set. The optional embedded furniture photos will be omitted.'
}
cargo build --locked --release -p phonemod --target x86_64-pc-windows-msvc
if ($LASTEXITCODE -ne 0) { throw 'Build failed. No DLL was installed.' }
$source = Join-Path $PSScriptRoot 'target\x86_64-pc-windows-msvc\release\phonemod.dll'
if (-not (Test-Path -LiteralPath $source -PathType Leaf)) { throw 'Compiled DLL was not found.' }
$out = Join-Path $PSScriptRoot 'build-output'
New-Item -ItemType Directory -Path $out -Force | Out-Null
Copy-Item -LiteralPath $source -Destination (Join-Path $out 'phonemod-v7-autopay.dll') -Force
Write-Host "Built: $out\phonemod-v7-autopay.dll"
Write-Host 'The game and its mods folder have not been changed.'
