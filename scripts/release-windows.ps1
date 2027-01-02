# Native build/install worker for `ssh win`. No personal checkout is modified.
param(
    [ValidateSet('Check', 'Prepare', 'Build', 'Install', 'Worker', 'Library')]
    [string]$Mode = 'Check',
    [string]$Commit,
    [string]$Artifacts,
    [string]$Expected,
    [string]$Job
)
$ErrorActionPreference = 'Stop'
$ProgressPreference = 'SilentlyContinue'
$cache = Join-Path $env:LOCALAPPDATA 'YoloForge\releases'
$repository = Join-Path $cache 'source.git'
$names = @('factory-runner.exe', 'yoloforge-gui.exe')

function Get-ConfiguredRunners([string]$catalog) {
    # Windows PowerShell 5 does not enumerate ConvertFrom-Json arrays in a
    # pipeline. Iterate the parsed array explicitly (also accepts one object).
    foreach ($runner in (Get-Content -LiteralPath $catalog -Raw | ConvertFrom-Json)) {
        if (!$runner.removed -and !$runner.removing -and $runner.server -ne 'http://127.0.0.1:17433') {
            $runner
        }
    }
}

function Get-Desktop {
    $account = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $guis = @(Get-CimInstance Win32_Process -Filter "Name='yoloforge-gui.exe'" | Where-Object {
        $owner = Invoke-CimMethod -InputObject $_ -MethodName GetOwner
        ($owner.Domain + '\' + $owner.User) -eq $account
    })
    if ($guis.Count -ne 1) { throw 'Exactly one YoloForge GUI must be running for this Windows account.' }
    $gui = $guis[0]
    if (!$gui.ExecutablePath -or !(Test-Path -LiteralPath $gui.ExecutablePath -PathType Leaf)) {
        throw 'The Windows GUI executable cannot be resolved.'
    }
    $catalog = Join-Path $env:APPDATA 'yoloforge\YoloForge\config\local-runners.json'
    $runners = @(Get-ConfiguredRunners $catalog)
    if (!$runners.Count) { throw 'No desktop-managed Windows runner is configured.' }
    return $gui
}

function Assert-FileHash([string]$path, [string]$expected) {
    $item = Get-Item -LiteralPath $path
    if ($item.Attributes -band [IO.FileAttributes]::ReparsePoint) { throw "Symlink artifact: $path" }
    if ($expected -notmatch '^[a-f0-9]{64}$' -or
        (Get-FileHash -LiteralPath $path -Algorithm SHA256).Hash.ToLowerInvariant() -ne $expected) {
        throw "Windows artifact missing or changed: $path"
    }
}

function Assert-Artifacts([string]$directory, [string]$hashes) {
    $directory = [IO.Path]::GetFullPath($directory)
    $prefix = [IO.Path]::GetFullPath((Join-Path $cache 'artifacts')) + '\'
    if (!$directory.StartsWith($prefix, [StringComparison]::OrdinalIgnoreCase)) {
        throw 'Windows artifacts must belong to the private release cache.'
    }
    $files = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($hashes)) | ConvertFrom-Json
    if (@($files.PSObject.Properties.Name).Count -ne $names.Count) { throw 'Incorrect artifact set.' }
    foreach ($name in $names) {
        Assert-FileHash (Join-Path $directory $name) $files.$name
    }
}

function Update-ReleaseSource([string]$source) {
    # As in release_native.py, an older commit must not reuse newer Cargo output
    # merely because its cached checkout has older mtimes. Touch only our clone.
    $root = [IO.Path]::GetFullPath($source)
    if (!$root.StartsWith('\\?\')) {
        if ($root.StartsWith('\\')) { $root = '\\?\UNC\' + $root.Substring(2) }
        else { $root = '\\?\' + $root }
    }
    $git = $root + '\.git\'
    $now = [DateTime]::UtcNow
    foreach ($path in [IO.Directory]::EnumerateFiles($root, '*', [IO.SearchOption]::AllDirectories)) {
        if ($path.StartsWith($git, [StringComparison]::OrdinalIgnoreCase)) { continue }
        if ([IO.File]::GetAttributes($path) -band [IO.FileAttributes]::ReparsePoint) { continue }
        [IO.File]::SetLastWriteTimeUtc($path, $now)
    }
}

function Invoke-ReleaseBuildProcess([string]$scriptPath, [string]$log) {
    # Windows PowerShell 5.1 turns redirected native stderr into ErrorRecords.
    # With Stop, even a blank progress line aborts before LASTEXITCODE is read.
    # Redirect at the process boundary instead; only the exit code decides.
    $stderr = $log + '.stderr'
    $process = Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList @(
        '-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass',
        '-File', ('"' + $scriptPath + '"'), '-BuildRelease'
    ) -NoNewWindow -PassThru -RedirectStandardOutput $log -RedirectStandardError $stderr
    try {
        # Start-Process -Wait waits for the entire process tree on Windows,
        # including persistent MSVC helpers such as mspdbsrv and vctip.
        # Retain the process handle and wait only for the build script itself.
        $null = $process.Handle
        $process.WaitForExit()
        $exitCode = $process.ExitCode
    }
    finally {
        $process.Dispose()
    }
    if ($exitCode -ne 0) {
        foreach ($path in @($log, $stderr)) {
            Get-Content -LiteralPath $path -Tail 60 | ForEach-Object { [Console]::Error.WriteLine($_) }
        }
        throw "Native Windows release build failed (exit $exitCode). Logs: $log, $stderr"
    }
}

function Invoke-Build {
    $lock = [IO.File]::Open((Join-Path $cache 'build.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
    $previousToolchain = $env:RUSTUP_TOOLCHAIN
    try {
        $source = Join-Path $cache "source\$Commit"
        if (!(Test-Path -LiteralPath $source)) {
            & git -c core.longpaths=true clone --shared --no-checkout -- $repository $source | Out-Null
            if ($LASTEXITCODE) { throw 'Cannot create private Windows release checkout.' }
            & git -C $source -c core.longpaths=true checkout --detach $Commit | Out-Null
            if ($LASTEXITCODE) { throw 'Cannot check out the Windows release commit.' }
        }
        $actual = & git -C $source rev-parse HEAD
        if ($LASTEXITCODE -or $actual -ne $Commit) { throw 'Windows release checkout has a different commit.' }
        $changes = & git -C $source status --porcelain --untracked-files=normal
        if ($LASTEXITCODE -or $changes) { throw 'Private Windows release checkout contains changes.' }
        Update-ReleaseSource $source
        # SSH inherits the user's default (possibly GNU). Pin this process and
        # its build child without changing rustup defaults or checkout overrides.
        $env:RUSTUP_TOOLCHAIN = '1.98.0-x86_64-pc-windows-msvc'
        $compiler = (& rustc -vV) -join "`n"
        if ($LASTEXITCODE -or $compiler -notmatch 'host: x86_64-pc-windows-msvc') {
            throw 'Windows release requires the native x64 MSVC Rust toolchain.'
        }
        $env:CARGO_TARGET_DIR = Join-Path $cache 'target'
        $env:YOLOFORGE_BUNDLE_DIR = $null
        $log = Join-Path $cache "build-$Commit.log"
        Invoke-ReleaseBuildProcess (Join-Path $source 'scripts\test-gui-windows.ps1') $log
        $directory = Join-Path $cache "artifacts\$Commit"
        [IO.Directory]::CreateDirectory($directory) | Out-Null
        $files = @{}
        foreach ($name in $names) {
            $destination = Join-Path $directory $name
            Copy-Item -LiteralPath (Join-Path $env:CARGO_TARGET_DIR "release\$name") -Destination $destination -Force
            $files[$name] = (Get-FileHash -LiteralPath $destination -Algorithm SHA256).Hash.ToLowerInvariant()
        }
        return @{ commit = $Commit; directory = $directory; files = $files; builder = $compiler }
    }
    finally {
        $env:RUSTUP_TOOLCHAIN = $previousToolchain
        $lock.Dispose()
    }
}

function Close-DesktopWindows($process, [int]$timeoutMilliseconds = 30000) {
    if ($process.HasExited) { return }
    if (!('YoloForge.Release.DesktopWindows' -as [type])) {
        Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;

namespace YoloForge.Release {
    public static class DesktopWindows {
        private delegate bool EnumWindow(IntPtr window, IntPtr parameter);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool EnumWindows(EnumWindow callback, IntPtr parameter);
        [DllImport("user32.dll")]
        private static extern uint GetWindowThreadProcessId(IntPtr window, out uint process);
        [DllImport("user32.dll")]
        private static extern bool IsWindowVisible(IntPtr window);
        [DllImport("user32.dll", SetLastError = true)]
        private static extern bool PostMessage(IntPtr window, uint message, IntPtr wParam, IntPtr lParam);

        public static void Close(int process) {
            int error = 0;
            bool enumerated = EnumWindows(delegate(IntPtr window, IntPtr parameter) {
                uint owner;
                GetWindowThreadProcessId(window, out owner);
                if (owner == process && IsWindowVisible(window) &&
                    !PostMessage(window, 0x0010, IntPtr.Zero, IntPtr.Zero)) {
                    error = Marshal.GetLastWin32Error();
                    return false;
                }
                return true;
            }, IntPtr.Zero);
            if (!enumerated) {
                throw new Win32Exception(error != 0 ? error : Marshal.GetLastWin32Error());
            }
        }
    }
}
'@
    }
    # CloseMainWindow targets only one HWND. SDL's project windows are independent:
    # each must receive WM_CLOSE so every window saves through its normal exit path.
    # Ignore hidden helper windows and never send a close to another process.
    [YoloForge.Release.DesktopWindows]::Close($process.Id)
    if (!$process.WaitForExit($timeoutMilliseconds)) {
        throw 'Windows GUI did not close normally; installed binaries remain unchanged.'
    }
}

function Install-DesktopBinaries([hashtable]$staged, [string]$directory) {
    foreach ($name in $names) {
        $target = Join-Path $directory $name
        if (Test-Path -LiteralPath $target) {
            # PowerShell 5.1 coerces $null to an empty string for .NET string
            # parameters. File.Replace needs a real null to omit the backup.
            [IO.File]::Replace($staged[$name], $target, [Management.Automation.Language.NullString]::Value)
        }
        else { [IO.File]::Move($staged[$name], $target) }
    }
}

function Install-Desktop {
    Assert-Artifacts $Artifacts $Expected
    $files = [Text.Encoding]::UTF8.GetString([Convert]::FromBase64String($Expected)) | ConvertFrom-Json
    $gui = Get-Desktop
    $process = [Diagnostics.Process]::GetProcessById($gui.ProcessId)
    if ($process.SessionId -ne [Diagnostics.Process]::GetCurrentProcess().SessionId) {
        throw 'Windows update task is not running in the GUI desktop session.'
    }
    # Hold the process handle before checking identity; never stop a recycled PID.
    $null = $process.Handle
    if ($process.MainModule.FileName -ne $gui.ExecutablePath) { throw 'GUI process identity changed.' }
    $directory = Split-Path $gui.ExecutablePath -Parent
    $staged = @{}
    try {
        foreach ($name in $names) {
            $target = Join-Path $directory ($name + '.release-' + [Guid]::NewGuid().ToString('N'))
            Copy-Item -LiteralPath (Join-Path $Artifacts $name) -Destination $target
            $staged[$name] = $target
            Assert-FileHash $target $files.$name
        }
        # Close normally so the GUI saves drafts/settings. Never force-terminate it.
        Close-DesktopWindows $process
        # Keep the original GUI arguments, without ever printing credentials.
        $arguments = $gui.CommandLine -replace '^\s*(?:"[^"]*"|\S+)\s*', ''
        try {
            Install-DesktopBinaries $staged $directory
            $restart = Start-Process -FilePath $gui.ExecutablePath -ArgumentList '--restart-local-runners' -WorkingDirectory $directory -Wait -PassThru
            if ($restart.ExitCode) { throw 'The desktop-managed Windows runner could not restart.' }
        }
        finally {
            $start = @{ FilePath = $gui.ExecutablePath; WorkingDirectory = $directory }
            if ($arguments) { $start.ArgumentList = $arguments }
            Start-Process @start
        }
    }
    finally {
        $process.Dispose()
        foreach ($path in $staged.Values) {
            if (Test-Path -LiteralPath $path) { Remove-Item -LiteralPath $path -Force }
        }
    }
}

function Start-InteractiveInstall {
    Assert-Artifacts $Artifacts $Expected
    $gui = Get-Desktop
    $identity = [Security.Principal.WindowsIdentity]::GetCurrent().Name
    $jobRoot = Join-Path $cache ('install-' + [Guid]::NewGuid().ToString('N'))
    [IO.Directory]::CreateDirectory($jobRoot) | Out-Null
    $worker = Join-Path $jobRoot 'worker.ps1'
    $jobFile = Join-Path $jobRoot 'job.json'
    # Invoke the pinned script in the interactive user's session, not SSH's
    # session 0. No password, elevated task or persistent service is needed.
    $script:WorkerScript | Set-Content -LiteralPath $worker -Encoding UTF8
    @{ commit = $Commit; artifacts = $Artifacts; expected = $Expected;
       result = (Join-Path $jobRoot 'result.json') } | ConvertTo-Json | Set-Content -LiteralPath $jobFile -Encoding UTF8
    $taskName = 'YoloForge-Release-' + [Guid]::NewGuid().ToString('N')
    $action = New-ScheduledTaskAction -Execute 'powershell.exe' -Argument (
        '-NoProfile -NonInteractive -ExecutionPolicy Bypass -File "' + $worker + '" -Mode Worker -Job "' + $jobFile + '"')
    $principal = New-ScheduledTaskPrincipal -UserId $identity -LogonType Interactive -RunLevel Limited
    $settings = New-ScheduledTaskSettingsSet -ExecutionTimeLimit ([TimeSpan]::Zero)
    try {
        Register-ScheduledTask -TaskName $taskName -Action $action -Principal $principal -Settings $settings | Out-Null
        Start-ScheduledTask -TaskName $taskName
        $deadline = [DateTime]::UtcNow.AddMinutes(10)
        $resultFile = Join-Path $jobRoot 'result.json'
        while (!(Test-Path -LiteralPath $resultFile)) {
            if ([DateTime]::UtcNow -gt $deadline) { throw "Windows update timed out. Job: $jobRoot" }
            Start-Sleep -Milliseconds 500
        }
        $result = Get-Content -LiteralPath $resultFile -Raw | ConvertFrom-Json
        if ($result.error) { throw $result.error }
        return $result
    }
    finally {
        Unregister-ScheduledTask -TaskName $taskName -Confirm:$false -ErrorAction SilentlyContinue
    }
}

if ($Mode -eq 'Library') { return }
# Capture this exact script for the scheduled task even when invoked over stdin.
$script:WorkerScript = $MyInvocation.MyCommand.ScriptBlock.ToString()
if ($Mode -in @('Build', 'Install') -and $Commit -notmatch '^[a-f0-9]{40,64}$') {
    throw 'A full release commit is required.'
}
switch ($Mode) {
    'Check' {
        Get-Command git,cargo,rustc,Register-ScheduledTask -ErrorAction Stop | Out-Null
        $null = Get-Desktop
        @{ repository = $repository } | ConvertTo-Json -Compress
    }
    'Prepare' {
        [IO.Directory]::CreateDirectory($cache) | Out-Null
        if (!(Test-Path -LiteralPath $repository)) {
            & git init --bare -- $repository | Out-Null
            if ($LASTEXITCODE) { throw 'Cannot initialize the Windows release repository.' }
        }
        @{ repository = $repository } | ConvertTo-Json -Compress
    }
    'Build' { Invoke-Build | ConvertTo-Json -Compress }
    'Install' { Start-InteractiveInstall | ConvertTo-Json -Compress }
    'Worker' {
        $request = Get-Content -LiteralPath $Job -Raw | ConvertFrom-Json
        $Commit = $request.commit
        $Artifacts = $request.artifacts
        $Expected = $request.expected
        $result = @{ installed = $Commit }
        $installLock = $null
        try {
            $installLock = [IO.File]::Open((Join-Path $cache 'install.lock'), 'OpenOrCreate', 'ReadWrite', 'None')
            Install-Desktop
        }
        catch { $result = @{ error = $_.Exception.Message } }
        finally { if ($installLock) { $installLock.Dispose() } }
        $temporary = $request.result + '.tmp'
        $result | ConvertTo-Json -Compress | Set-Content -LiteralPath $temporary -Encoding UTF8
        Move-Item -LiteralPath $temporary -Destination $request.result
    }
}
