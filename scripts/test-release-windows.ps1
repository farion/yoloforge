# Offline worker behavior fixtures. Only inert child scripts run; no real builds or tasks.
param([string]$WorkerScript)
$ErrorActionPreference = 'Stop'
if (!$WorkerScript) { $WorkerScript = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'release-windows.ps1') -Raw }
$tokens = $null
$parseErrors = $null
$null = [Management.Automation.Language.Parser]::ParseInput($WorkerScript, [ref]$tokens, [ref]$parseErrors)
if ($parseErrors.Count) { throw ($parseErrors | Out-String) }
. ([ScriptBlock]::Create($WorkerScript)) -Mode Library
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('yf release test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$cache = $testRoot
$repository = Join-Path $cache 'source.git'
$Commit = 'a' * 40
$script:gitCalls = @()
$script:builds = 0
$script:wrongCommit = $false
$script:dirty = $false
$script:buildFailure = $false
$script:silentBuildFailure = $false
$script:taskFailure = $false
$script:registered = 0
$script:unregistered = 0
$script:compilerFailure = $false
$script:compilerHost = 'x86_64-pc-windows-msvc'
$originalToolchain = $env:RUSTUP_TOOLCHAIN
$originalDescendant = $env:YOLOFORGE_TEST_BUILD_DESCENDANT
$env:RUSTUP_TOOLCHAIN = 'stable-x86_64-pc-windows-gnu'

function Assert($condition, [string]$message) {
    if (!$condition) { throw $message }
}
function Assert-Throws([scriptblock]$action, [string]$pattern) {
    $failure = $null
    try { & $action } catch { $failure = $_ }
    if (!$failure -or $failure.Exception.Message -notmatch $pattern) {
        throw "Expected error matching '$pattern', received '$failure'"
    }
}
function git {
    $script:gitCalls += ,$args
    $global:LASTEXITCODE = 0
    if ($args -contains 'clone') {
        [IO.Directory]::CreateDirectory($args[-1]) | Out-Null
        $file = Join-Path $args[-1] 'fixture.rs'
        [IO.File]::WriteAllText($file, 'release fixture')
        [IO.File]::SetLastWriteTimeUtc($file, [DateTime]::new(2001, 1, 1))
        $metadata = Join-Path $args[-1] '.git'
        [IO.Directory]::CreateDirectory($metadata) | Out-Null
        $file = Join-Path $metadata 'config'
        [IO.File]::WriteAllText($file, 'git fixture')
        [IO.File]::SetLastWriteTimeUtc($file, [DateTime]::new(2001, 1, 1))
        $scripts = Join-Path $args[-1] 'scripts'
        [IO.Directory]::CreateDirectory($scripts) | Out-Null
        [IO.File]::WriteAllText((Join-Path $scripts 'test-gui-windows.ps1'), @'
param([switch]$BuildRelease)
$ErrorActionPreference = 'Stop'
if (!$BuildRelease) { throw 'Missing release argument.' }
if ($env:RUSTUP_TOOLCHAIN -ne '1.98.0-x86_64-pc-windows-msvc') { throw 'Wrong child toolchain.' }
if ($env:YOLOFORGE_TEST_BUILD_EXIT_CODE -eq '24') { exit 24 }
[Console]::Out.WriteLine('fixture build stdout')
[Console]::Error.WriteLine('')
[Console]::Error.WriteLine('fixture compiler stderr')
if ($env:YOLOFORGE_TEST_BUILD_EXIT_CODE -ne '0') { exit ([int]$env:YOLOFORGE_TEST_BUILD_EXIT_CODE) }
[IO.Directory]::CreateDirectory((Join-Path $env:CARGO_TARGET_DIR 'release')) | Out-Null
foreach ($name in @('factory-runner.exe', 'yoloforge-gui.exe')) {
    [IO.File]::WriteAllText((Join-Path $env:CARGO_TARGET_DIR "release\$name"), "fixture $name")
}
if ($env:YOLOFORGE_TEST_BUILD_DESCENDANT) {
    $child = Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList @(
        '-NoProfile', '-NonInteractive', '-Command', 'Start-Sleep -Seconds 30'
    ) -NoNewWindow -PassThru -RedirectStandardOutput ($env:YOLOFORGE_TEST_BUILD_DESCENDANT + '.stdout') -RedirectStandardError ($env:YOLOFORGE_TEST_BUILD_DESCENDANT + '.stderr')
    [IO.File]::WriteAllText($env:YOLOFORGE_TEST_BUILD_DESCENDANT, [string]$child.Id)
}
exit 0
'@)
    }
    elseif ($args -contains 'rev-parse') {
        if ($script:wrongCommit) { return ('b' * 40) }
        return $Commit
    }
    elseif ($args -contains 'status' -and $script:dirty) { return ' M fixture.rs' }
}
function rustc {
    Assert ($env:RUSTUP_TOOLCHAIN -eq '1.98.0-x86_64-pc-windows-msvc') 'The release must explicitly select the pinned native MSVC toolchain.'
    $global:LASTEXITCODE = [int]$script:compilerFailure
    return "host: $script:compilerHost"
}
function Start-Process {
    param(
        $FilePath, $ArgumentList, [switch]$NoNewWindow, [switch]$Wait, [switch]$PassThru,
        $RedirectStandardOutput, $RedirectStandardError
    )
    Assert ($env:RUSTUP_TOOLCHAIN -eq '1.98.0-x86_64-pc-windows-msvc') 'The build subprocess must inherit the verified MSVC toolchain.'
    $script:builds++
    $previous = $env:YOLOFORGE_TEST_BUILD_EXIT_CODE
    try {
        $env:YOLOFORGE_TEST_BUILD_EXIT_CODE = '0'
        if ($script:buildFailure) { $env:YOLOFORGE_TEST_BUILD_EXIT_CODE = '23' }
        if ($script:silentBuildFailure) { $env:YOLOFORGE_TEST_BUILD_EXIT_CODE = '24' }
        # Exercise the real native process and stream handling, not a PowerShell
        # function pretending to be powershell.exe (which cannot reproduce it).
        Microsoft.PowerShell.Management\Start-Process @PSBoundParameters
    }
    finally {
        $env:YOLOFORGE_TEST_BUILD_EXIT_CODE = $previous
    }
}
function Get-Desktop { return @{ ExecutablePath = 'C:\fixture\yoloforge-gui.exe' } }
function New-ScheduledTaskAction { return @{} }
function New-ScheduledTaskPrincipal { return @{} }
function New-ScheduledTaskSettingsSet { return @{} }
function Register-ScheduledTask { $script:registered++ }
function Unregister-ScheduledTask { $script:unregistered++ }
function Start-ScheduledTask {
    $jobRoot = Get-ChildItem -LiteralPath $cache -Directory -Filter 'install-*' |
        Sort-Object CreationTimeUtc -Descending | Select-Object -First 1
    $request = Get-Content -LiteralPath (Join-Path $jobRoot.FullName 'job.json') -Raw | ConvertFrom-Json
    $result = @{ installed = $Commit }
    if ($script:taskFailure) { $result = @{ error = 'fixture controlled restart failed' } }
    $result | ConvertTo-Json | Set-Content -LiteralPath $request.result -Encoding UTF8
}

try {
    $installed = Join-Path $testRoot 'desktop with spaces'
    [IO.Directory]::CreateDirectory($installed) | Out-Null
    foreach ($existing in @($true, $false)) {
        $pending = @{}
        foreach ($name in $names) {
            $target = Join-Path $installed $name
            if ($existing) { [IO.File]::WriteAllText($target, "old $name") }
            elseif (Test-Path -LiteralPath $target) { Remove-Item -LiteralPath $target }
            $pending[$name] = $target + '.release-fixture'
            [IO.File]::WriteAllText($pending[$name], "new $name")
        }
        Install-DesktopBinaries $pending $installed
        foreach ($name in $names) {
            Assert ([IO.File]::ReadAllText((Join-Path $installed $name)) -eq "new $name") "Incorrect installed binary: $name"
            Assert (!(Test-Path -LiteralPath $pending[$name])) "Staged binary was not consumed: $name"
        }
        Assert (@(Get-ChildItem -LiteralPath $installed).Count -eq 2) 'Installation created unexpected backup files.'
    }
    $pending = @{}
    foreach ($name in $names) {
        $target = Join-Path $installed $name
        $pending[$name] = $target + '.release-fixture'
        [IO.File]::WriteAllText($pending[$name], "blocked $name")
    }
    $locked = [IO.File]::Open((Join-Path $installed $names[0]), 'Open', 'Read', 'None')
    $failure = $null
    try {
        try { Install-DesktopBinaries $pending $installed } catch { $failure = $_ }
        Assert ($failure -and $failure.Exception.InnerException -is [IO.IOException]) 'A locked destination must report an I/O failure.'
    }
    finally { $locked.Dispose() }
    foreach ($name in $names) {
        Assert ([IO.File]::ReadAllText((Join-Path $installed $name)) -eq "new $name") 'A failed replacement changed an installed binary.'
        Assert ([IO.File]::ReadAllText($pending[$name]) -eq "blocked $name") 'A failed replacement lost a staged binary.'
    }
    $catalog = Join-Path $cache 'catalog.json'
    @(
        @{ id = 'local'; server = 'http://127.0.0.1:17433'; removed = $false },
        @{ id = 'windows'; server = 'https://factory.example'; removed = $false },
        @{ id = 'removed'; server = 'https://factory.example'; removed = $true },
        @{ id = 'removing'; server = 'https://factory.example'; removing = $true }
    ) | ConvertTo-Json | Set-Content -LiteralPath $catalog -Encoding UTF8
    $selected = @(Get-ConfiguredRunners $catalog)
    Assert ($selected.Count -eq 1 -and $selected[0].id -eq 'windows') 'PowerShell must enumerate the catalog array and preserve inactive runners.'
    @{ id = 'single'; server = 'https://factory.example' } |
        ConvertTo-Json | Set-Content -LiteralPath $catalog -Encoding UTF8
    Assert (@(Get-ConfiguredRunners $catalog).Count -eq 1) 'A single-runner catalog must also work.'
    $descendantFile = Join-Path $testRoot 'descendant.pid'
    $env:YOLOFORGE_TEST_BUILD_DESCENDANT = $descendantFile
    try {
        $built = Invoke-Build
        $descendantId = [int](Get-Content -LiteralPath $descendantFile -Raw)
        Assert ($null -ne (Get-Process -Id $descendantId -ErrorAction SilentlyContinue)) 'Build completion waited for the persistent compiler helper.'
    }
    finally {
        $env:YOLOFORGE_TEST_BUILD_DESCENDANT = $originalDescendant
        if (Test-Path -LiteralPath $descendantFile) {
            Stop-Process -Id ([int](Get-Content -LiteralPath $descendantFile -Raw)) -Force -ErrorAction SilentlyContinue
        }
    }
    Assert ($env:RUSTUP_TOOLCHAIN -eq 'stable-x86_64-pc-windows-gnu') 'A successful build changed the caller toolchain.'
    Assert ($script:builds -eq 1) 'The native build was not requested.'
    Assert ($built.commit -eq $Commit) 'The builder returned a different commit.'
    Assert ($built.files.Count -eq 2) 'The GUI or runner artifact is missing.'
    $buildLog = Join-Path $cache "build-$Commit.log"
    Assert ((Get-Content -LiteralPath $buildLog -Raw) -match 'fixture build stdout') 'Native stdout was not retained.'
    Assert ((Get-Content -LiteralPath ($buildLog + '.stderr') -Raw) -match 'fixture compiler stderr') 'Native stderr was not retained.'
    $source = Join-Path $cache "source\$Commit"
    Assert ((Get-Item -LiteralPath (Join-Path $source 'fixture.rs')).LastWriteTimeUtc.Year -gt 2001) 'Cached source timestamps were not refreshed.'
    Assert ((Get-Item -LiteralPath (Join-Path $source '.git\config')).LastWriteTimeUtc.Year -eq 2001) 'Git metadata was modified.'
    Assert ($script:gitCalls[0] -contains '--shared') 'The build must use native Git.'
    Assert ($env:CARGO_TARGET_DIR -eq (Join-Path $cache 'target')) 'Cargo output entered the source tree.'
    Assert-Throws { Assert-Artifacts $testRoot '' } 'private release cache'
    $Artifacts = $built.directory
    $Expected = [Convert]::ToBase64String([Text.Encoding]::UTF8.GetBytes(($built.files | ConvertTo-Json -Compress)))
    Assert-Artifacts $Artifacts $Expected
    $staged = Join-Path $testRoot 'staged-gui.exe'
    Copy-Item -LiteralPath (Join-Path $Artifacts 'yoloforge-gui.exe') -Destination $staged
    Assert-FileHash $staged $built.files['yoloforge-gui.exe']
    [IO.File]::WriteAllText($staged, 'changed during staging')
    Assert-Throws { Assert-FileHash $staged $built.files['yoloforge-gui.exe'] } 'missing or changed'
    $script:wrongCommit = $true
    Assert-Throws { Invoke-Build } 'different commit'
    $script:wrongCommit = $false
    $script:dirty = $true
    Assert-Throws { Invoke-Build } 'contains changes'
    $script:dirty = $false
    Assert ($script:builds -eq 1) 'An invalid source was built.'
    $script:compilerFailure = $true
    Assert-Throws { Invoke-Build } 'native x64 MSVC Rust toolchain'
    Assert ($script:builds -eq 1) 'A failed compiler probe started a build.'
    Assert ($env:RUSTUP_TOOLCHAIN -eq 'stable-x86_64-pc-windows-gnu') 'A failed compiler probe changed the caller toolchain.'
    $script:compilerFailure = $false
    foreach ($hostTriple in @('x86_64-pc-windows-gnu', 'aarch64-pc-windows-msvc')) {
        $script:compilerHost = $hostTriple
        Assert-Throws { Invoke-Build } 'native x64 MSVC Rust toolchain'
        Assert ($script:builds -eq 1) 'A non-x64-MSVC compiler started a build.'
        Assert ($env:RUSTUP_TOOLCHAIN -eq 'stable-x86_64-pc-windows-gnu') 'A rejected compiler changed the caller toolchain.'
    }
    $script:compilerHost = 'x86_64-pc-windows-msvc'
    $script:buildFailure = $true
    $previousError = [Console]::Error
    $diagnosticWriter = [IO.StringWriter]::new()
    try {
        [Console]::SetError($diagnosticWriter)
        Assert-Throws { Invoke-Build } 'release build failed \(exit 23\)'
    }
    finally {
        [Console]::SetError($previousError)
        $diagnostics = $diagnosticWriter.ToString()
        $diagnosticWriter.Dispose()
    }
    Assert ($diagnostics -match 'fixture build stdout') 'Build failure did not report stdout.'
    Assert ($diagnostics -match 'fixture compiler stderr') 'Build failure did not report stderr.'
    Assert-Artifacts $Artifacts $Expected
    Assert ($env:RUSTUP_TOOLCHAIN -eq 'stable-x86_64-pc-windows-gnu') 'A failed build changed the caller toolchain.'
    $script:buildFailure = $false
    $script:silentBuildFailure = $true
    Assert-Throws { Invoke-Build } 'release build failed \(exit 24\)'
    Assert-Artifacts $Artifacts $Expected
    Assert ($env:RUSTUP_TOOLCHAIN -eq 'stable-x86_64-pc-windows-gnu') 'A silent failure changed the caller toolchain.'
    $script:silentBuildFailure = $false
    $env:RUSTUP_TOOLCHAIN = $null
    $null = Invoke-Build
    Assert ($null -eq $env:RUSTUP_TOOLCHAIN) 'The build did not restore an unset toolchain.'
    $script:WorkerScript = $WorkerScript
    $result = Start-InteractiveInstall
    Assert ($result.installed -eq $Commit) 'A successful interactive task was not returned.'
    Assert ($script:registered -eq 1 -and $script:unregistered -eq 1) 'The temporary task was not cleaned up.'
    $script:taskFailure = $true
    Assert-Throws { Start-InteractiveInstall } 'controlled restart failed'
    Assert ($script:registered -eq 2 -and $script:unregistered -eq 2) 'A failed task was not cleaned up.'
    [IO.File]::WriteAllText((Join-Path $Artifacts 'yoloforge-gui.exe'), 'changed')
    Assert-Throws { Assert-Artifacts $Artifacts $Expected } 'missing or changed'
    Write-Output 'PASS: Existing/missing desktop binaries, locked replacement preservation, native child stderr/exit handling, diagnostics, Windows toolchain selection/restoration, build, exact commit, dirty source, artifact integrity, task success/failure and cleanup.'
}
finally {
    $env:RUSTUP_TOOLCHAIN = $originalToolchain
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
