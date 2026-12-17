# Windows PowerShell 5.1+ / PowerShell 7 on Windows; no administrator rights required.
# Launches one user-selected GUI and leaves it running. Close the app using its tray menu.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)] [string]$App,
    [ValidateRange(10, 3600)] [int]$SettleSeconds = 300,
    [string]$SaveAs
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
$exe = Get-Item -LiteralPath $App
if ($exe.PSIsContainer -or $exe.Extension -ne '.exe') { throw 'Provide a Windows GUI .exe path.' }
if (Get-Process -Name $exe.BaseName -ErrorAction SilentlyContinue) {
    throw "Exit any running $($exe.BaseName) instances via the tray first."
}
if ($SaveAs -and (Test-Path -LiteralPath $SaveAs)) { throw "Refusing to overwrite $SaveAs" }
$clock = [System.Diagnostics.Stopwatch]::new()
function Read-Sample {
    $proc.Refresh()
    if ($proc.HasExited) { throw 'The original process exited. This trial is invalid; use the installed GUI executable directly, not a launcher.' }
    [pscustomobject]@{
        ElapsedSeconds = $clock.Elapsed.TotalSeconds
        CpuSeconds = $proc.TotalProcessorTime.TotalSeconds
        WorkingSetMiB = [Math]::Round($proc.WorkingSet64 / 1MB, 2)
        PrivateMiB = [Math]::Round($proc.PrivateMemorySize64 / 1MB, 2)
    }
}
function Measure-Phase([string]$Phase, [int]$Seconds) {
    $first = Read-Sample
    $last = $first
    $cpu = $null
    if ($Seconds -gt 0) {
        Write-Host "Leave the GUI idle for $Seconds seconds ($Phase)."
        $window = [Math]::Min(30, $Seconds)
        if ($Seconds -gt $window) { Start-Sleep -Seconds ($Seconds - $window) }
        $first = Read-Sample
        Start-Sleep -Seconds $window
        $last = Read-Sample
        $cpu = [Math]::Round(100 * ($last.CpuSeconds - $first.CpuSeconds) / ($last.ElapsedSeconds - $first.ElapsedSeconds), 3)
    }
    [pscustomobject]@{
        App = $exe.Name
        ProcessId = $proc.Id
        Phase = $Phase
        ObservedUtc = [DateTime]::UtcNow.ToString('o')
        SecondsFromLaunch = [Math]::Round($last.ElapsedSeconds, 2)
        ApproxReadySeconds = $readySeconds
        IdleSeconds = $Seconds
        WorkingSetMiB = $last.WorkingSetMiB
        PrivateMiB = $last.PrivateMiB
        IdleCpuPercentOfOneCore = $cpu
    }
}

Write-Host 'Warm up the GUI once and dismiss onboarding before timing. Use an ordinary, non-admin PowerShell window.'
Write-Host 'Have one test PNG ready. Press Enter immediately when the tray icon becomes visible after launch.'
[void](Read-Host 'Press Enter to launch')
$clock.Start()
$proc = Start-Process -FilePath $exe.FullName -WorkingDirectory $exe.DirectoryName -PassThru
[void](Read-Host 'Tray ready? Press Enter now')
$readySeconds = [Math]::Round($clock.Elapsed.TotalSeconds, 2)
$rows = @(Measure-Phase 'tray ready' 0)
$rows += Measure-Phase 'initial idle' $SettleSeconds
$rows | Format-Table Phase, WorkingSetMiB, PrivateMiB, IdleCpuPercentOfOneCore
[void](Read-Host 'Ctrl-drag the test PNG onto WebP. Press Enter when the output exists and conversion has finished')
$rows += Measure-Phase 'just converted' 0
$rows += Measure-Phase 'idle after conversion' $SettleSeconds
Write-Host "Approximate time to tray icon: $readySeconds seconds"
$rows | Format-Table Phase, WorkingSetMiB, PrivateMiB, IdleCpuPercentOfOneCore -AutoSize
if ($SaveAs) {
    $options = @{}
    if ($PSVersionTable.PSVersion.Major -lt 6) { $options['NoTypeInformation'] = $true }
    $rows | Export-Csv -LiteralPath $SaveAs -Encoding UTF8 -NoClobber @options
    Write-Host "Saved $SaveAs"
}
Write-Host 'Done. Exit the GUI through its own tray menu before testing the other app.'
