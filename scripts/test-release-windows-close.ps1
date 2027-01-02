# Real HWND fixtures only; never closes or starts a user's GUI, runner or service.
param([string]$WorkerScript)
$ErrorActionPreference = 'Stop'
if (!$WorkerScript) { $WorkerScript = Get-Content -LiteralPath (Join-Path $PSScriptRoot 'release-windows.ps1') -Raw }
. ([ScriptBlock]::Create($WorkerScript)) -Mode Library
$testRoot = Join-Path ([IO.Path]::GetTempPath()) ('yf close test-' + [Guid]::NewGuid().ToString('N'))
[IO.Directory]::CreateDirectory($testRoot) | Out-Null
$fixture = Join-Path $testRoot 'windows.ps1'
@'
param([string]$Root, [int]$Count, [switch]$Refuse)
$ErrorActionPreference = 'Stop'
Add-Type -AssemblyName System.Windows.Forms
$context = New-Object System.Windows.Forms.ApplicationContext
$hidden = New-Object System.Windows.Forms.Form
$null = $hidden.Handle
$hidden.Add_FormClosing({
    [IO.File]::WriteAllText((Join-Path $Root 'hidden-closed'), 'helper received close')
})
$script:remaining = $Count
$script:forms = @()
for ($index = 0; $index -lt $Count; $index++) {
    $form = New-Object System.Windows.Forms.Form
    $form.Text = "Inert release close fixture $index"
    $form.Tag = $index
    $form.ShowInTaskbar = $false
    $form.Add_FormClosing({
        param($sender, $event)
        if ($Refuse) {
            $event.Cancel = $true
            [IO.File]::WriteAllText((Join-Path $Root 'refused'), 'still running')
        }
    })
    $form.Add_FormClosed({
        param($sender, $event)
        [IO.File]::WriteAllText((Join-Path $Root ("saved-" + $sender.Tag)), 'draft saved')
        $script:remaining--
        if ($script:remaining -eq 0) { $context.ExitThread() }
    })
    $form.Show()
    $script:forms += $form
}
[IO.File]::WriteAllText((Join-Path $Root 'ready'), (($script:forms | ForEach-Object { "handle=$($_.Handle) visible=$($_.Visible)" }) -join '; '))
[Windows.Forms.Application]::Run($context)
$hidden.Dispose()
'@ | Set-Content -LiteralPath $fixture -Encoding UTF8

function Start-Fixture([string]$name, [int]$count, [switch]$refuse) {
    $root = Join-Path $testRoot $name
    [IO.Directory]::CreateDirectory($root) | Out-Null
    $arguments = @('-NoProfile', '-NonInteractive', '-ExecutionPolicy', 'Bypass', '-STA', '-File', ('"' + $fixture + '"'),
        '-Root', ('"' + $root + '"'), '-Count', $count)
    if ($refuse) { $arguments += '-Refuse' }
    $stdout = Join-Path $root 'stdout.log'
    $stderr = Join-Path $root 'stderr.log'
    $process = Start-Process -FilePath (Join-Path $PSHOME 'powershell.exe') -ArgumentList $arguments -NoNewWindow -PassThru -RedirectStandardOutput $stdout -RedirectStandardError $stderr
    $null = $process.Handle
    $script:children += $process
    $deadline = [DateTime]::UtcNow.AddSeconds(20)
    while (!(Test-Path -LiteralPath (Join-Path $root 'ready'))) {
        if ($process.HasExited -or [DateTime]::UtcNow -gt $deadline) {
            throw ("Window fixture failed: $name`n" + (Get-Content -LiteralPath $stderr -Raw))
        }
        Start-Sleep -Milliseconds 50
    }
    return $process
}
function Assert($condition, [string]$message) {
    if (!$condition) { throw $message }
}
$script:children = @()
try {
    $other = Start-Fixture 'unrelated' 1
    foreach ($count in @(1, 3)) {
        $name = "windows-$count"
        $process = Start-Fixture $name $count
        try { Close-DesktopWindows $process 5000 }
        catch {
            [Console]::Error.WriteLine("Fixture $name PID=$($process.Id) session=$($process.SessionId) main=$($process.MainWindowHandle)")
            Get-ChildItem -LiteralPath (Join-Path $testRoot $name) | ForEach-Object {
                [Console]::Error.WriteLine($_.Name + ': ' + (Get-Content -LiteralPath $_.FullName -Raw))
            }
            throw
        }
        Assert $process.HasExited 'Not all project windows closed.'
        for ($index = 0; $index -lt $count; $index++) {
            $saved = Join-Path $testRoot "$name\saved-$index"
            Assert ((Get-Content -LiteralPath $saved -Raw) -eq 'draft saved') 'A window bypassed normal draft saving.'
        }
        Assert (!(Test-Path -LiteralPath (Join-Path $testRoot "$name\hidden-closed"))) 'A hidden helper window received a close request.'
        Assert (!$other.HasExited) 'An unrelated process received a close request.'
    }
    $refusing = Start-Fixture 'refusing' 1 -refuse
    $failure = $null
    try { Close-DesktopWindows $refusing 500 } catch { $failure = $_ }
    Assert ($failure -and $failure.Exception.Message -match 'did not close normally') 'A refused close must fail before installation.'
    Assert (!$refusing.HasExited) 'A refusing window was force-terminated.'
    Assert (Test-Path -LiteralPath (Join-Path $testRoot 'refusing\refused')) 'The refusing window received no normal close request.'
    Close-DesktopWindows $process 500
    Assert (!$other.HasExited) 'An already exited process affected another process.'
    Write-Output 'PASS: Single/multiple native windows save and exit normally; unrelated processes, refused close and already exited processes are safe.'
}
finally {
    foreach ($child in $script:children) {
        # Only inert fixture children may be force-stopped during test cleanup.
        if (!$child.HasExited) { $child.Kill(); $child.WaitForExit() }
        $child.Dispose()
    }
    Remove-Item -LiteralPath $testRoot -Recurse -Force
}
