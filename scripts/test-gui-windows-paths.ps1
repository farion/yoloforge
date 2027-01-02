# Native path regression fixtures; only a tiny, dependency-free Cargo crate is built.
param([string]$BuildScriptPath = (Join-Path $PSScriptRoot 'test-gui-windows.ps1'))
$ErrorActionPreference = 'Stop'
. $BuildScriptPath -PathLibrary
Add-Type @'
using System.Runtime.InteropServices;
public static class GuiBuildDrives {
    [DllImport("kernel32.dll", CharSet = CharSet.Unicode, SetLastError = true)]
    [return: MarshalAs(UnmanagedType.Bool)]
    public static extern bool DefineDosDevice(uint flags, string drive, string target);
    [DllImport("kernel32.dll")]
    public static extern uint GetLogicalDrives();
}
'@
function Assert($condition, [string]$message) {
    if (!$condition) { throw $message }
}
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('yf cargo paths-' + [Guid]::NewGuid().ToString('N'))
$originalLocation = Get-Location
$originalTarget = $env:CARGO_TARGET_DIR
$originalToolchain = $env:RUSTUP_TOOLCHAIN
try {
    [IO.Directory]::CreateDirectory($testRoot) | Out-Null
    $existing = Join-Path $testRoot 'existing cache'
    [IO.Directory]::CreateDirectory($existing) | Out-Null
    [IO.File]::WriteAllText((Join-Path $existing 'keep.txt'), 'existing cache data')
    $existingDrive = Mount-BuildPath $existing
    Assert ([IO.File]::ReadAllText((Join-Path $existingDrive 'keep.txt')) -eq 'existing cache data') 'Mapping changed existing cache data.'
    $missing = Join-Path $testRoot 'missing\nested target'
    $targetDrive = Mount-BuildPath $missing
    Assert ([IO.Directory]::Exists($targetDrive)) 'The Cargo target alias points to a missing directory.'
    Assert ([IO.Directory]::Exists($missing)) 'The physical Cargo target directory was not created.'
    $extended = '\\?\' + (Join-Path $testRoot 'extended\cargo home')
    $homeDrive = Mount-BuildPath $extended
    Assert ([IO.Directory]::Exists($homeDrive)) 'An extended-length cache path was not prepared.'
    Set-Location $testRoot
    $relativeDrive = Mount-BuildPath 'relative\cache'
    Assert ([IO.Directory]::Exists((Join-Path $testRoot 'relative\cache'))) 'A relative cache path was not resolved against the working directory.'
    [IO.File]::WriteAllText((Join-Path $relativeDrive 'marker'), 'relative cache')
    Assert ([IO.File]::Exists((Join-Path $testRoot 'relative\cache\marker'))) 'The relative cache alias points elsewhere.'

    $crate = Join-Path $testRoot 'crate'
    [IO.Directory]::CreateDirectory((Join-Path $crate 'src')) | Out-Null
    [IO.File]::WriteAllText((Join-Path $crate 'Cargo.toml'), "[package]`nname = `"path-fixture`"`nversion = `"0.0.0`"`nedition = `"2021`"`n")
    [IO.File]::WriteAllText((Join-Path $crate 'src\lib.rs'), 'pub fn fixture() {}')
    $env:CARGO_TARGET_DIR = $targetDrive
    $env:RUSTUP_TOOLCHAIN = '1.98.0-x86_64-pc-windows-msvc'
    & cargo check --offline --manifest-path (Join-Path $crate 'Cargo.toml')
    Assert ($LASTEXITCODE -eq 0) 'Cargo failed with a fresh target cache mapped as a drive root.'
    Assert ([IO.Directory]::Exists((Join-Path $missing 'debug'))) 'Cargo did not use the requested physical target cache.'
    Write-Output 'PASS: Existing, missing, nested, extended and relative build paths; real Cargo with fresh target drive root.'
}
finally {
    Set-Location $originalLocation
    $env:CARGO_TARGET_DIR = $originalTarget
    $env:RUSTUP_TOOLCHAIN = $originalToolchain
    foreach ($drive in $mounts.Keys) {
        if (![GuiBuildDrives]::DefineDosDevice(7, $drive, $mounts[$drive])) {
            throw "Cannot remove fixture drive $drive"
        }
    }
    if (Test-Path -LiteralPath $testRoot) { Remove-Item -LiteralPath $testRoot -Recurse -Force }
}
