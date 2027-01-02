# Run focused native tests without MSVC's long-path failures.
# Drive aliases point at existing directories and are removed after the run.
# Invoke with powershell.exe -NoProfile -ExecutionPolicy Bypass -File
# scripts/test-gui-windows.ps1 -TestFilter <filter> (policy applies only to that process).
param(
    [string[]]$TestFilter,
    [switch]$CheckAllTargets,
    [string]$Package = 'factory-gui',
    [switch]$Library,
    [string]$Features,
    [switch]$BuildRelease,
    [switch]$PathLibrary
)

$ErrorActionPreference = 'Stop'
if (!$CheckAllTargets -and !$TestFilter -and !$BuildRelease -and !$PathLibrary) { throw 'Specify -TestFilter, -CheckAllTargets or -BuildRelease.' }
$root = Split-Path $PSScriptRoot -Parent
$location = Get-Location
$mounts = @{}
$savedEnv = @{}
$fixtureTemp = $null
$exitCode = 1

function Native-Path([string]$path) {
    if ($path.StartsWith('\\?\UNC\')) { return '\\' + $path.Substring(8) }
    if ($path.StartsWith('\\?\')) { return $path.Substring(4) }
    return $path
}

function Mount-BuildPath([string]$path) {
    $path = Native-Path $path
    $path = $ExecutionContext.SessionState.Path.GetUnresolvedProviderPathFromPSPath($path)
    $target = '\??\' + $path
    $directory = '\\?\' + $path
    if ($path.StartsWith('\\')) {
        $target = '\??\UNC\' + $path.Substring(2)
        $directory = '\\?\UNC\' + $path.Substring(2)
    }
    # DefineDosDevice accepts nonexistent targets. Cargo cannot create a missing
    # drive root (it has no parent/file name), so prepare the physical directory
    # before exposing the alias. This also covers fresh externally set caches.
    [IO.Directory]::CreateDirectory($directory) | Out-Null
    foreach ($number in 90..68) {
        $drive = ([char]$number).ToString() + ':'
        if ([GuiBuildDrives]::GetLogicalDrives() -band (1 -shl ($number - 65))) { continue }
        # Unlike legacy path parsers, the raw NT target supports long paths.
        if (![GuiBuildDrives]::DefineDosDevice(1, $drive, $target)) {
            throw [ComponentModel.Win32Exception]::new([Runtime.InteropServices.Marshal]::GetLastWin32Error())
        }
        $mounts[$drive] = $target
        return "$drive\"
    }
    throw 'No free drive letter for Windows native tests.'
}

if ($PathLibrary) { return }

try {
    # VS discovery also needs ProgramData in an isolated runner environment.
    $savedEnv['SystemDrive'] = $env:SystemDrive
    if (!$env:SystemDrive) { $env:SystemDrive = [IO.Path]::GetPathRoot($PSHOME).TrimEnd('\') }
    $savedEnv['ProgramData'] = $env:ProgramData
    if (!$env:ProgramData) {
        # Isolated Runner profiles may omit the variable which .NET itself
        # uses to resolve this known folder. Read Windows' configured path.
        $env:ProgramData = [Microsoft.Win32.Registry]::GetValue(
            'HKEY_LOCAL_MACHINE\SOFTWARE\Microsoft\Windows NT\CurrentVersion\ProfileList',
            'ProgramData', $null)
        if ($env:ProgramData) {
            $env:ProgramData = $env:ProgramData.Replace('%SystemDrive%', $env:SystemDrive)
        }
        if (!$env:ProgramData) { throw 'Windows ProgramData directory cannot be resolved.' }
        if (![IO.Path]::IsPathRooted($env:ProgramData)) { throw 'Windows ProgramData path is not absolute.' }
    }
    # Windows PowerShell's .NET Framework compiler rejects extended TEMP paths.
    foreach ($name in @('TEMP', 'TMP')) {
        $value = [Environment]::GetEnvironmentVariable($name, 'Process')
        $savedEnv[$name] = $value
        if ($value) { [Environment]::SetEnvironmentVariable($name, (Native-Path $value), 'Process') }
    }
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
    # Batch files reject an extended-length cwd as a UNC directory before
    # VsDevCmd even runs. Establish the workspace alias before toolchain setup.
    $workspaceDrive = Mount-BuildPath $root
    Set-Location $workspaceDrive
    # Import the installed x64 C/C++ toolchain, not just link.exe on PATH:
    # native dependencies also need cl.exe, rc.exe and Windows SDK libraries.
    $vswhere = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\Installer\vswhere.exe'
    $installation = & $vswhere -latest -products '*' -requires Microsoft.VisualStudio.Component.VC.Tools.x86.x64 -property installationPath
    $devcmd = $null
    if ($installation) { $devcmd = Join-Path $installation 'Common7\Tools\VsDevCmd.bat' }
    if (!$devcmd) {
        # Isolated runner profiles may not expose vswhere's installation catalog.
        $pattern = Join-Path ([Environment]::GetFolderPath('ProgramFilesX86')) 'Microsoft Visual Studio\*\*\Common7\Tools\VsDevCmd.bat'
        $devcmd = Get-ChildItem $pattern | Sort-Object FullName -Descending | Select-Object -First 1 -ExpandProperty FullName
    }
    if (!$devcmd) { throw 'Visual Studio C++ Build Tools are required.' }
    $toolEnv = & cmd.exe /d /c "`"$devcmd`" -no_logo -arch=x64 -host_arch=x64 >nul && set"
    if ($LASTEXITCODE -ne 0) { throw 'Cannot initialize Visual Studio C++ Build Tools.' }
    foreach ($line in $toolEnv) {
        if ($line -match '^([^=]+)=(.*)$') {
            $name = $matches[1]
            if (!$savedEnv.ContainsKey($name)) {
                $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
            }
            [Environment]::SetEnvironmentVariable($name, $matches[2], 'Process')
        }
    }

    foreach ($name in @('CARGO_HOME', 'CARGO_TARGET_DIR', 'CARGO_ENCODED_RUSTFLAGS', 'CMAKE_GENERATOR')) {
        if (!$savedEnv.ContainsKey($name)) {
            $savedEnv[$name] = [Environment]::GetEnvironmentVariable($name, 'Process')
        }
    }
    if (!$env:CMAKE_GENERATOR) {
        # Native CMake generators do not depend on VS's per-profile COM catalog.
        if (Get-Command ninja.exe -ErrorAction SilentlyContinue) { $env:CMAKE_GENERATOR = 'Ninja' }
        else { $env:CMAKE_GENERATOR = 'NMake Makefiles' }
    }
    $sysroot = & rustc --print sysroot
    if ($LASTEXITCODE -ne 0) { throw 'Cannot locate the active Rust toolchain.' }
    $cargoHome = $env:CARGO_HOME
    if (!$cargoHome) { $cargoHome = [IO.Path]::Combine((Native-Path $env:USERPROFILE), '.cargo') }
    $target = $env:CARGO_TARGET_DIR
    if (!$target) {
        $target = Join-Path $root 'target'
    }
    if (![IO.Path]::IsPathRooted($target)) { $target = Join-Path $root $target }

    $env:CARGO_TARGET_DIR = Mount-BuildPath $target
    $env:CARGO_HOME = Mount-BuildPath $cargoHome
    # Git canonicalizes worktree paths, so drive aliases cannot shorten its
    # inherited GIT_DIR. Its helpers reject >MAX_PATH even with core.longpaths.
    # Use a private, physically short temp root for these native fixtures only.
    $fixtureTemp = Join-Path $env:ProgramData ("yf-test-" + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($fixtureTemp) | Out-Null
    $env:TEMP = $fixtureTemp
    $env:TMP = $fixtureTemp
    # Keep rustflags independent of transient drive letters. A cancelled test
    # process can leave an alias occupied; choosing another free letter must
    # not invalidate every dependency's build fingerprint on the next run.
    $linker = Join-Path (Native-Path $sysroot.Trim()) 'lib\rustlib\x86_64-pc-windows-msvc\bin\rust-lld.exe'
    if (!(Test-Path $linker)) { throw "Rust's bundled x64 MSVC linker is missing: $linker" }

    # LLVM accepts canonical long paths embedded in existing Cargo artifacts.
    # Short aliases alone do not repair those embedded paths or the sysroot.
    $flags = $env:CARGO_ENCODED_RUSTFLAGS
    if (!$flags -and $env:RUSTFLAGS) {
        $flags = ($env:RUSTFLAGS -split '\s+' | Where-Object { $_ }) -join [char]31
    }
    if ($flags) { $flags += [char]31 }
    $env:CARGO_ENCODED_RUSTFLAGS = $flags + '-C' + [char]31 + "linker=$linker"
    if ($BuildRelease) { $env:CARGO_ENCODED_RUSTFLAGS += [char]31 + '-Dwarnings' }
    Set-Location $workspaceDrive
    $testArgs = @('test', '--locked', '-p', $Package)
    if ($CheckAllTargets) { $testArgs = @('check', '--locked', '-p', $Package, '--all-targets') }
    if ($BuildRelease) { $testArgs = @('build', '--locked', '--release', '-p', 'factory-runner', '-p', 'factory-gui') }
    if ($Library) { $testArgs += '--lib' }
    if ($Features) { $testArgs += @('--features', $Features) }
    if (!$CheckAllTargets -and !$BuildRelease) {
        $testArgs += '--'
        $testArgs += $TestFilter
    }
    & cargo @testArgs
    $exitCode = $LASTEXITCODE
}
catch {
    [Console]::Error.WriteLine($_.ScriptStackTrace)
    throw
}
finally {
    Set-Location $location
    foreach ($drive in $mounts.Keys) {
        # Remove only this invocation's exact alias, never another mapping.
        if (![GuiBuildDrives]::DefineDosDevice(7, $drive, $mounts[$drive])) {
            Write-Warning "Cannot remove temporary build drive $drive"
            $exitCode = 1
        }
    }
    foreach ($name in $savedEnv.Keys) {
        [Environment]::SetEnvironmentVariable($name, $savedEnv[$name], 'Process')
    }
    if ($fixtureTemp -and (Test-Path -LiteralPath $fixtureTemp)) {
        # Delete only the directory allocated by this invocation, not the
        # Runner's shared temp directory or any pre-existing user directory.
        Remove-Item -LiteralPath $fixtureTemp -Recurse -Force
    }
}
exit $exitCode
