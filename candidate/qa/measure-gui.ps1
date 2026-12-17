# Same-PC interactive benchmark for official Filee and a feature-preserving candidate.
# Run only in a disposable Windows test account/VM. No kill, installs, network or registry changes.
[CmdletBinding()]
param(
    [Parameter(Mandatory = $true)] [string]$App,
    [Parameter(Mandatory = $true)] [string]$Lab,
    [Parameter(Mandatory = $true)] [ValidatePattern('^[a-zA-Z0-9][a-zA-Z0-9_-]{0,63}$')] [string]$Label,
    [ValidateRange(1, 60)] [int]$Trial = 1,
    [ValidateRange(40, 3600)] [int]$IdleSeconds = 300,
    [string]$Version,
    [string]$TrialNotes,
    [switch]$PrepareOnly,
    [switch]$EagerToast
)
Set-StrictMode -Version Latest
$ErrorActionPreference = 'Stop'
if ([Environment]::OSVersion.Platform -ne [PlatformID]::Win32NT) {
    throw 'This benchmark measures the native Windows shell. Run it on a Windows test desktop.'
}
$exe = Get-Item -LiteralPath $App
if ($exe.PSIsContainer -or $exe.Extension -ne '.exe') { throw 'Use the actual desktop .exe, not a launcher script.' }
if (-not (Test-Path -LiteralPath (Join-Path $exe.DirectoryName 'filee.portable') -PathType Leaf)) {
    throw 'Use an extracted copy of the portable build (filee.portable marker required).'
}
if (Get-Process -Name @('Filee',$exe.BaseName,'filee-cli') -ErrorAction SilentlyContinue) {
    throw 'Exit any running Filee/filee-cli copy through its tray or original terminal before benchmarking.'
}
$labPath = (Get-Item -LiteralPath $Lab).FullName
if (-not (Test-Path -LiteralPath $labPath -PathType Container)) { throw 'Create an empty lab directory yourself first.' }
$profile = Join-Path $labPath ('profile-' + $Label)
$token = 'filee-a-b-qa-profile-v1'
$marker = Join-Path $profile '.qa-owned-profile'
if (Test-Path -LiteralPath $profile) {
    $item = Get-Item -LiteralPath $profile -Force
    if (-not $item.PSIsContainer -or $item.Attributes.HasFlag([IO.FileAttributes]::ReparsePoint)) {
        throw 'Refusing any non-directory or reparse-point profile.'
    }
    if (-not (Test-Path -LiteralPath $marker -PathType Leaf) -or (Get-Content -LiteralPath $marker -Raw).Trim() -ne $token) {
        throw 'Refusing an existing profile not created by this harness. Do not use a personal profile.'
    }
} elseif (-not $PrepareOnly) {
    throw 'First use -PrepareOnly, decline imported data, finish onboarding and exit the app normally.'
} else {
    New-Item -ItemType Directory -Path $profile | Out-Null
    New-Item -Path $marker -ItemType File -Value $token | Out-Null
}
$outPath = Join-Path $labPath ("$Label-$Trial.csv")
if (-not $PrepareOnly -and (Test-Path -LiteralPath $outPath)) { throw "Refusing to overwrite $outPath" }

Write-Host "App executable: $($exe.FullName)"
Write-Host "Disposable profile: $profile"
if (-not $PrepareOnly) {
    Write-Host 'Open the tray overflow, and ready a disposable source PNG in an Explorer window.'
    Write-Host 'Use the same trigger/options, file fixture, display scaling and power plan for both builds.'
    [void](Read-Host 'Press Enter to start')
}
$clock = [Diagnostics.Stopwatch]::StartNew()
# Start-Process inherits a temporary setup from this parent; restore parent values immediately after launch.
$oldProfile = $env:FILEE_DATA_DIR
$oldToast = $env:FILEE_EAGER_TOAST
try {
    $env:FILEE_DATA_DIR = $profile
    $env:FILEE_EAGER_TOAST = if ($EagerToast) { '1' } else { $null }
    $proc = Start-Process -WorkingDirectory $exe.DirectoryName -FilePath $exe.FullName -PassThru
} finally {
    $env:FILEE_DATA_DIR = $oldProfile
    $env:FILEE_EAGER_TOAST = $oldToast
}
if ($PrepareOnly) {
    Write-Host 'Choose Start fresh, not Import existing data. Match optional engines and settings across labels.'
    Write-Host 'Disable auto-update checks in the prepared test profile or use a network-isolated VM.'
    Write-Host 'Exit normally when setup is done. This preparation run is not timed.'
    exit
}

function Read-Core {
    $proc.Refresh()
    if ($proc.HasExited) { throw 'The original process exited. Use the true desktop EXE; do not compare a launcher.' }
    [pscustomobject]@{
        Elapsed = $clock.Elapsed.TotalSeconds
        CPU = $proc.TotalProcessorTime.TotalSeconds
        WorkingSetBytes = $proc.WorkingSet64
        PrivateBytes = $proc.PrivateMemorySize64
        Threads = $proc.Threads.Count
        Handles = $proc.HandleCount
    }
}

function Snapshot-Phase([string]$Phase, [int]$Settle, [Nullable[double]]$ReadySeconds, [Nullable[double]]$ActionSeconds) {
    $cpu = $null
    if ($Settle -gt 0) {
        Write-Host "Leave Filee untouched for $Settle seconds: $Phase."
        Start-Sleep -Seconds ($Settle - 30)
        $before = Read-Core
        Start-Sleep -Seconds 30
        $after = Read-Core
        $cpu = [Math]::Round(100 * ($after.CPU - $before.CPU) / ($after.Elapsed - $before.Elapsed), 4)
    } else {
        $after = Read-Core
    }
    # Record live descendant snapshots for comparison without mistaking a missing engine for lighter work.
    $descendants = @()
    try {
        $queue = [Collections.Generic.Queue[int]]::new()
        $queue.Enqueue($proc.Id)
        $seen = [Collections.Generic.HashSet[int]]::new()
        [void]$seen.Add($proc.Id)
        while ($queue.Count -gt 0 -and $seen.Count -lt 250) {
            $active = $queue.Dequeue()
            foreach ($child in Get-CimInstance -ClassName Win32_Process -Filter "ParentProcessId=$active" -ErrorAction Stop) {
                if ($seen.Add([int]$child.ProcessId)) {
                    $queue.Enqueue([int]$child.ProcessId)
                    $descendants += $child.Name
                }
            }
        }
        $children = ($descendants | Sort-Object) -join ';'
    } catch {
        $children = 'unavailable'
    }
    [pscustomobject]@{
        Label = $Label
        Trial = $Trial
        Phase = $Phase
        AppVersion = $null
        ExeSHA256 = $null
        WindowsVersion = [Environment]::OSVersion.Version.ToString()
        EagerToast = [bool]$EagerToast
        Utc = [DateTime]::UtcNow.ToString('o')
        Id = $proc.Id
        ReadySeconds_Manual = $ReadySeconds
        FirstJobSeconds_Manual = $ActionSeconds
        SecondsSinceLaunch = [Math]::Round($after.Elapsed, 3)
        SettleSeconds = $Settle
        WorkingSetMiB = [Math]::Round($after.WorkingSetBytes / 1MB, 2)
        PrivateCommitMiB = [Math]::Round($after.PrivateBytes / 1MB, 2)
        IdleCPUPercentOfOneCore = $cpu
        Threads = $after.Threads
        Handles = $after.Handles
        ChildrenAtSample = $children
        Notes = $TrialNotes
    }
}

[void](Read-Host 'Press Enter when the tray icon actually appears')
$ready = [Math]::Round($clock.Elapsed.TotalSeconds,3)
$rows = @(Snapshot-Phase 'tray ready' 0 $ready $null)
$rows += Snapshot-Phase 'initial settled idle' $IdleSeconds $ready $null
Write-Host 'Begin the same Explorer drag in every trial. Note whether the first toast shows promptly.'
[void](Read-Host 'Press Enter immediately before starting the drag')
$actionStart = $clock.Elapsed.TotalSeconds
[void](Read-Host 'Press Enter immediately after the valid output is ready and any visible job is done')
$action = [Math]::Round($clock.Elapsed.TotalSeconds - $actionStart, 3)
$rows += Snapshot-Phase 'just converted' 0 $ready $action
$rows += Snapshot-Phase 'settled idle after conversion' $IdleSeconds $ready $action
# Hash/read version after the final sample so verification does not pre-read the entire executable at launch.
$sha = (Get-FileHash -LiteralPath $exe.FullName -Algorithm SHA256).Hash
$binaryVersion = if ($Version) { $Version } else { $exe.VersionInfo.ProductVersion }
foreach ($row in $rows) { $row.AppVersion = $binaryVersion; $row.ExeSHA256 = $sha }
$options = @{}
if ($PSVersionTable.PSVersion.Major -lt 6) { $options['NoTypeInformation'] = $true }
$rows | Export-Csv -LiteralPath $outPath -NoClobber -Encoding UTF8 @options
$rows | Format-Table Phase, WorkingSetMiB, PrivateCommitMiB, IdleCPUPercentOfOneCore, Threads, Handles -AutoSize
Write-Host ("Manual tray ready: {0}s; manual first gesture/job: {1}s; saved {2}" -f $ready, $action, $outPath)
Write-Host 'Exit through the app tray before the next run. These trials do not validate the output by themselves.'
