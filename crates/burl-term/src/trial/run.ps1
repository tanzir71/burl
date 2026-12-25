# Run with pwsh -NoProfile -File from a fresh process. Nothing is installed.
param([switch]$CompileOnly, [switch]$SkipPty)
$ErrorActionPreference = 'Stop'
$root = (Resolve-Path "$PSScriptRoot/../../../..").Path
Set-Location $root
$out = Join-Path $root 'target/vt-trial'
$package = 'ghostty-vt-1.1.0-x86_64-windows-gnu'
$sdk = Join-Path $out $package
$archive = "$sdk.zip"
New-Item -ItemType Directory -Force -Path $out | Out-Null
if (!(Test-Path -LiteralPath $archive)) {
    Invoke-WebRequest "https://release.files.ghostty.org/libghostty-vt/1.1.0/$package.zip" -OutFile $archive
}
if ((Get-FileHash -LiteralPath $archive).Hash -ne '60682358c929102311e06f73581359bbf2f14deeb6aa146ceb56d013755a2d7c') {
    throw 'Unexpected Ghostty archive'
}
Expand-Archive -LiteralPath $archive -DestinationPath $out -Force
if (!(Get-Command cl.exe -ErrorAction SilentlyContinue)) {
    $vs = & "$([Environment]::GetFolderPath('ProgramFilesX86'))\Microsoft Visual Studio\Installer\vswhere.exe" -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    if (!$vs) { throw 'Install the Visual Studio x64 C++ build tools' }
    & "$vs\Common7\Tools\Launch-VsDevShell.ps1" -Arch amd64 -HostArch amd64 -SkipAutomaticLocation
}
Set-Location $root
cl.exe /nologo /std:c17 /O2 /MD /W4 /I"$sdk\include" /c "$PSScriptRoot\bridge.c" /Fo"$out\bridge.obj"
if ($LASTEXITCODE) { throw 'Compiling the C adapter failed' }
lib.exe /nologo /OUT:"$out\burl_vt.lib" "$out\bridge.obj"
if ($LASTEXITCODE) { throw 'Creating the import library failed' }
if ($CompileOnly) { return }
$env:PATH = "$sdk\bin;$env:PATH"
if (!(Get-Command vim.exe -ErrorAction SilentlyContinue) -and (Test-Path "$env:ProgramFiles\Git\usr\bin\vim.exe")) {
    $env:PATH += ";$env:ProgramFiles\Git\usr\bin"
}
function Test-BurlConsole([string]$Engine) {
    Write-Host "Running ConPTY checks with $Engine"
    $env:BURL_SHELL = 'pwsh.exe'
    cargo test --release --locked -p burl-term --test blocks -- --ignored --nocapture --test-threads=1
    if ($LASTEXITCODE) { throw "ConPTY checks failed for $Engine" }
}
if (!$SkipPty) { Test-BurlConsole 'alacritty_terminal' }
$env:CARGO_TARGET_DIR = "$out\build"
$env:CARGO_ENCODED_RUSTFLAGS = @('--cfg', 'burl_vt_trial', '-L', "native=$out", '-L', "native=$sdk\lib") -join [char]31
cargo test --release --locked -p burl-term --lib trial:: -- --nocapture --test-threads=1
if ($LASTEXITCODE) { throw 'Engine comparison failed' }
if (!$SkipPty) { Test-BurlConsole 'libghostty-vt' }
